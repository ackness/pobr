# Temporary build and real-test data

PoBR tracks code, interpretation rules, contracts and one data declaration.
Complete version directories, dictionaries and external shared files are ignored;
`data/CURRENT` selects the intended version but supplies no payload fallback.

Run before a build or a test that reads real game data:

```sh
mise run data:prepare
```

CI explicitly prepares data before Rust runtime tests, Web tests/builds and
script tests that inspect the real catalog. Quick Rust format/check does not need
complete data. Pure importer/archive/cache tests use small synthetic fixtures.
A historical snapshot is prepared only through an explicit older lock; it never
replaces `CURRENT` and is a byte-bound comparison input rather than newly
certified official source data. The compact release is packaged separately from
the prepared snapshot.

[`pipeline/data.lock.json`](../data.lock.json) is the only data declaration.
Under `pobr-data-lock/v3`, it pins only the immutable external inputs (target,
locale, owner Release assets `inputs.facts` and `inputs.locale`, immutable
`compat_seed`, and optional `test_fixtures`); compiled outputs (`snapshot_manifest`,
`runtime_identity`, compact `release_id`) are derived reproducibly from those
inputs plus tracked `rules/` and `tools/pobr-pack/`, verified by `data:prepare`
and recorded in the ignored `data/<patch>/generated/prepared-receipt.json`
(bound by `lock_sha256` and `compiler_inputs_sha256`). Active v3 locks carrying
legacy output pins are rejected; historical `pobr-data-lock/v2` locks remain
accepted for replay/rollback.
A source is either a GitHub Release asset (`repository`, `tag`, `asset`;
downloaded from `https://github.com/<repository>/releases/download/<tag>/<asset>`,
or through `gh release download` with `POBR_RELEASE_TRANSPORT=gh`) or, for an
artifact locked before Releases, a full immutable Git commit, its `handoff/*`
tag and a path; Git fetches use the 40-character revision. Release entries also
record the owner's `receipt.json` pin, `producer_commit` and `contract_version`,
written by `mise run data:bump` (`pipeline/imports/data_bump.py`). ZIP
parts additionally pin their embedded manifest and expanded size. The lock holds
no publisher-internal state (publication indexes, descriptor chains, lock
generations): `validate` rejects those retired fields. The retained
language Git tree pins its original manifest, then authenticates every listed
file, including evidence, before projecting only `i18n/` into runtime data.
Evidence, reviewed supplement packages and verification sidecars are never player
payloads. Existing v3 and reviewed-only display guards remain independent.

The game part carries `trade_crafting_sources.json`, which RePoE projects from
its neutral crafting facts ([catalog projection](https://github.com/ackness/repoe/blob/master/RePoE/docs/release/pobr_crafting_catalog.md)); PoBR projects no data,
and a lock with a `crafting` input is rejected.
A lock with any other schema is rejected, so there is one declaration format.

A ZIP part has schema `pobr-build-data-part/v1`, exact `target`, `kind` and a
`files` map of canonical paths to `{bytes, sha256}`. Game members use
`data/<patch>/{base,overlay,generated}/...`, the game snapshot manifest and
an explicit subset of `data/overlay-common/*.json`. Language members use only
`data/<patch>/i18n/<language>/...`. Cross-owner paths, intersections, missing members,
wrong targets and undeclared paths reject the whole composition.

Each owner declares only its own members. The game snapshot manifest (pinned
by the lock's `snapshot_manifest`) lists the game members, `domains` and
`contract_version`; it lists no `i18n/` file and no `languages`. `prepare`
composes the runtime `data/<patch>/manifest.json` from it plus every language
member (path and SHA-256) and the languages the language part provides, as
sorted compact JSON (`compose_manifest`). A language release (changed bytes,
new members, a new language) therefore needs no game release; the runtime
identity depends only on the two parts and the shared rules. A game snapshot
that still lists `i18n/` or `languages` (`game/0.5.5.5-1` and older) is
rejected with a pointer to a newer game package. The lock's `locale` may be
any language tag the language part provides. An archive is
processed data with its original producer/provenance; storing it in RePoE does
not reclassify retained community output as official RePoE facts.

The retained language format `poe2-retained-locale-publication/v1` is also
supported directly. Its `i18n/...` members map to `data/<patch>/i18n/...` without
rewriting bytes; authenticated `evidence/...` stays outside the runtime root.
The target is separate from observed SC client identity, which remains unknown.

Shared ownership follows the original per-file provenance:

| Owner | Files |
| --- | --- |
| RePoE retained game facts | `totem_varieties`, `passive_jewel_slots`, `boss_poise_thresholds`, `item_granted_skills` |
| RePoE retained compatibility | `high_precision_mods`, `vendor_name_aliases`, `buff_definitions` |
| PoBR interpretation/configuration code | `special_mods`, `local_mods` |

The data lock pins PoBR's two local rule files. PoBR's nine
`*_config_options.json` files are engine code in
`crates/pobr-gamedata/src/domains/config_options/` (compiled in), not data-pack
input. The composer reads only that list;
external/local intersections fail. The four game facts retain their original
patch and source metadata; the three compatibility files retain their vendor
pins and limitations, including the unresolved buff-reference drift. Game part
metadata separately identifies the nine mixed numeric/interpretation or derived
outputs retained in this batch. Their payload bytes remain unchanged; RePoE
storage does not move the interpretation/selection code out of PoBR.

All inputs are authenticated before a fresh complete bundle is published.
`data_bundle` verifies the schema-3 inventory and original runtime identity.
An interrupted import leaves no complete output. Explicit `--out` retains a
verified bundle; `--install data` uses temporary expanded inputs and installs only
the ignored version/external shared files. It never rewrites `CURRENT` or local
rules. An intact stale same-version install — every runtime file still listed in
and matching its own manifest — is replaced in place, preserving the local
`patch/` and maintenance layers; an owner-published shared file that differs is
refreshed the same way. Edited, corrupt or unlisted installs and changed
PoBR-owned shared rules still reject rather than being repaired or silently
selected; remove `data/<version>` to re-import. The default loader and all
CLI/WASM DTOs stay unchanged.

Downloads live in an ignored hash-addressed cache; set `POBR_DATA_CACHE` to
share one cache across worktrees — every cache hit is still pin-verified.
`--offline` rejects a cache
miss or corruption and never consults tracked/history snapshots, local hints,
latest revisions or another data version. Explicit `--game` / `--language`
paths replace a download for one owner and must match exactly the same pins. Local paths
are command arguments, never version-lock fields. Deleting an ignored prepared
version and rerunning prepare rebuilds it from its external owner pins;
rerunning prepare on an intact stale same-version install refreshes it in place.

Under `pobr-data-lock/v3`, `pipeline/data.lock.json` pins only external inputs;
the compiled `snapshot_manifest`, `runtime_identity` and compact `release_id`
are derived reproducibly from those inputs plus tracked `rules/` and
`tools/pobr-pack/` and sealed into the ignored
`data/<patch>/generated/prepared-receipt.json` by `prepare` (and verified
fail-closed by `data:pack`, CI `runtime --expected-id`, and `package-wasm`).
For historical v2 locks, those three values come from the lock directly, and
`mise run data:bump` prints the before/after identities whenever a bump moves
them. Older version directories are not inputs; historical Git objects are
neither rewritten nor used as runtime fallbacks. `check_data_ownership.py`
rejects full payloads forced into PoBR's Git index.

Gem descriptions come from the game part's optional
`overlay/gem_descriptions.json` and the language part's `display_texts.json`
scopes; no separate display input is imported. See the
[description contract](../../docs/data-architecture.md#3-发布与导入契约).

Focused tests: `test_build_data.py` covers owner/path separation, retained language
evidence, shared intersections, exact identity, data-lock schema and tag rules,
archive/cache corruption, missing/unpublished pins, CURRENT gating and
tracked-data rejection. These synthetic contracts are not Rust calculation or
remote CI evidence.

The optional `test_fixtures` package retains eleven API response samples in RePoE for mock
development and UI contracts. They are opaque historical test inputs, with unknown
original client identity, rather than current game-fact references. Preparation
validates the archive, manifest, target (the entry's `target`, recorded by
`data:bump` when the lock moves to a new patch, else the lock target) and exact
inventory before materializing
ignored `web/src/fixtures/*.json`; complete fixture tables cannot be tracked.
If the lock omits `test_fixtures`, preparation skips fixture import and installation.
Small synthetic unit fixtures remain in the tests that own their behavior.

Real-data gamedata and build tests check structural invariants directly against
the prepared snapshot without binding manifest hashes or exact vendor row
counts; exact count and field-preservation tests live on synthetic fixtures in
their owning crates. Tests never bless or mutate the immutable prepared bundle.
Historical COMBAT references similarly select their declared rollback version;
the current-data gate remains separate.
