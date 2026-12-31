#!/usr/bin/env bash
# The same gate runs locally (all stages) and in CI (one parallel/sharded stage per runner).
set -euo pipefail

stage=all
if [[ ${1:-} == --stage ]]; then
  stage="${2:?expected stage name after --stage}"
  shift 2
fi

logs=$(mktemp -d)
names=()
pids=()
interrupted=0

terminate_jobs() {
  local pid
  for pid in "${pids[@]}"; do
    # Each job runs in its own process group (`set -m`), so signalling -$pid stops nested children too.
    kill -TERM -- -"$pid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null || true
  done
  wait 2>/dev/null || true
}

cleanup() {
  if [[ $interrupted == 0 ]]; then
    wait 2>/dev/null || true
  fi
  rm -rf "$logs"
}

on_signal() {
  local sig=$1 code=$2
  interrupted=1
  trap - INT TERM
  terminate_jobs
  exit "$code"
}

trap cleanup EXIT
trap 'on_signal INT 130' INT
trap 'on_signal TERM 143' TERM

start_job() {
  local name=$1
  shift
  echo "Starting $name"
  set -m
  "$@" > "$logs/$name" 2>&1 &
  local pid=$!
  set +m
  names+=("$name")
  pids+=("$pid")
}

wait_jobs() {
  local i status=0
  for i in "${!pids[@]}"; do
    echo "== ${names[i]} =="
    wait "${pids[i]}" || {
      status=$?
      echo "${names[i]} failed (exit $status)" >&2
    }
    cat "$logs/${names[i]}"
  done
  names=()
  pids=()
  return "$status"
}

check_installer() {
  for shell in sh bash; do
    "$shell" -n install.sh
    "$shell" -n scripts/test-install.sh
    "$shell" -s -- --help < install.sh > /dev/null
    for option in --uninstall --clean --upgrade --unknown; do
      status=0
      # No tools or home directory should be needed to reject arguments.
      env -i PATH=/dev/null "$(command -v "$shell")" -s -- "$option" < install.sh 2>/dev/null || status=$?
      test "$status" = 2
    done
  done
  sh scripts/test-install.sh
  bash -n scripts/pages.sh
}

build_wasm() {
  scripts/build-wasm.sh --fetch
}

check_rust_lint_native() {
  cargo fmt --all --check
  cargo clippy --locked --workspace --exclude pobr-wasm --all-targets -- -D warnings
}

check_rust_lint_wasm() {
  # Check debug-only WASM code and native host tests without compiling wasm-bindgen in native jobs.
  cargo clippy --locked -p pobr-wasm --target wasm32-unknown-unknown -- -D warnings
  cargo clippy --locked -p pobr-wasm --all-targets -- -D warnings
  cargo test --locked -p pobr-wasm
}

check_cli_release() {
  RUSTFLAGS="--remap-path-prefix=$HOME=build --remap-path-prefix=$PWD=source" \
    CARGO_PROFILE_RELEASE_STRIP=symbols cargo build --locked --release -p pobr
  target/release/pobr serve --stdio < docs/session.ndjson |
    jq -e -s 'length == 4 and all(.[]; .ok == true)
      and .[0].result.session_id == 1
      and .[1].result.complete == true
      and .[1].result.deltas[0].metric == "max_mana"
      and .[1].result.deltas[0].delta == 20
      and .[2].result.complete == true
      and .[2].result.metrics.max_mana == 300
      and .[3].result.closed == true'
  python3 -I .githooks/scan-hygiene.py files target/release/pobr
}

export_runtime_env() {
  export POBR_NEXT_PACK="$PWD/web/public/data/game-pack.json"
  export POBR_NEXT_LOCALE_EN="$PWD/web/public/data/locale-en.json"
  export POBR_NEXT_LOCALE_CN="$PWD/web/public/data/locale-zh-CN.json"
  export POBR_NEXT_LOCALE_TW="$PWD/web/public/data/locale-zh-TW.json"
}

check_rust_tests() {
  export_runtime_env
  if [[ $stage == rust-test && -n ${POBR_TEST_SHARD:-} ]]; then
    python3 -I scripts/ci-rust-tests.py --exclude pobr-wasm --shard "$POBR_TEST_SHARD"
  else
    cargo test --locked --workspace --exclude pobr-wasm
  fi
}

check_rust_all() {
  check_rust_lint_native
  check_rust_lint_wasm
  check_cli_release
  check_rust_tests
}

check_sdk() {
  bun test packages/sdk/src/index.test.ts apps/worker/src/index.test.ts
  (
    cd web
    pnpm exec tsc --ignoreConfig --strict --noEmit --target ES2022 --module NodeNext --allowImportingTsExtensions \
      ../packages/sdk/src/index.ts ../apps/worker/src/index.ts
  )
}

build_web() {
  python3 -I scripts/release-benchmark.py check-data
  pnpm --dir web run build
  python3 -I .githooks/scan-hygiene.py files web/dist
}

package_assets() {
  local tag out
  tag="v$(python3 -I scripts/release.py version)"
  out="$PWD/target/delivery"
  mkdir -p "$out"
  start_job data-archive tar -czf "$out/pobr-data-$tag.tar.gz" LICENSE -C web/public/data game-pack.json locale-{en,zh-CN,zh-TW}.json
  start_job wasm-archive tar -czf "$out/pobr-wasm-$tag-web.tar.gz" LICENSE -C web/public/wasm pobr_wasm{.js,.d.ts,_bg.wasm,_bg.wasm.d.ts}
  start_job web-archive tar -czf "$out/pobr-web-$tag.tar.gz" -C web/dist .
  wait_jobs
}

if [[ $stage != all && $stage != rust-test && $stage != wasm-web && $stage != universe && $# -gt 0 ]]; then
  echo "Unexpected arguments for --stage $stage: $*" >&2
  exit 2
fi

case "$stage" in
  hygiene)
    start_job installer check_installer
    start_job hygiene-tests python3 -I scripts/test-hygiene.py
    start_job data-tests python3 -I scripts/test-data.py
    start_job ci-tools-tests python3 -I scripts/test-ci-tools.py
    start_job benchmark-tests python3 -I scripts/test-benchmark.py
    start_job version-check python3 -I scripts/release.py version
    wait_jobs
    ;;
  js-test)
    pnpm --dir web install --frozen-lockfile
    check_sdk
    bun test --cwd web
    ;;
  rust-lint-native)
    check_rust_lint_native
    ;;
  rust-lint-wasm)
    check_rust_lint_wasm
    ;;
  rust-test)
    python3 -I scripts/prepare-data.py "$@"
    check_rust_tests
    ;;
  cli-release)
    check_cli_release
    ;;
  universe)
    python3 -I scripts/prepare-data.py "$@"
    check_cli_release
    python3 -I scripts/benchmark_universe.py --baseline scripts/benchmark-universe-baseline.json
    ;;
  wasm-web)
    start_job runtime python3 -I scripts/prepare-data.py "$@"
    start_job dependencies pnpm --dir web install --frozen-lockfile
    start_job wasm build_wasm
    wait_jobs

    start_job data-scan python3 -I .githooks/scan-hygiene.py files web/public/data
    start_job web-build build_web
    wait_jobs

    package_assets
    ;;
  all)
    # Keep Cargo jobs sequential locally and finish all writes to public/ before Vite copies it.
    start_job installer check_installer
    start_job hygiene-tests python3 -I scripts/test-hygiene.py
    start_job data-tests python3 -I scripts/test-data.py
    start_job ci-tools-tests python3 -I scripts/test-ci-tools.py
    start_job benchmark-tests python3 -I scripts/test-benchmark.py
    start_job runtime python3 -I scripts/prepare-data.py "$@"
    start_job dependencies pnpm --dir web install --frozen-lockfile
    start_job wasm build_wasm
    wait_jobs

    start_job rust check_rust_all
    start_job data-scan python3 -I .githooks/scan-hygiene.py files web/public/data
    start_job sdk check_sdk
    start_job web-build build_web
    wait_jobs

    # Run web-tests after Cargo and Vite finish so Bun's 5s per-test timeout is not CPU-starved on 4-core runners.
    bun test --cwd web
    package_assets
    ;;
  *)
    echo "Unknown --stage: $stage" >&2
    exit 2
    ;;
esac
