"""Promote a strictly verified, reviewed v3 input lock to tracked production pins."""

import argparse
import copy
from pathlib import Path

from devtools import ROOT
from devtools.patch_sync_pr import compare_against_existing, lock_order_from_doc, patch_tuple
from pipeline.imports.data_imports import encoded, pinned, regular, replace_atomically, require, validate_pin
from pipeline.runtime import build_data, data_bundle as bundle, data_snapshot, runtime_pack, v3_lock


def adoption_lock(previous, reviewed, receipt, *, baseline_snapshot=None):
    previous_patch = build_data.validate(previous)
    patch = v3_lock.validate(reviewed)
    require(patch_tuple(patch) >= patch_tuple(previous_patch), "Refusing patch downgrade")
    if previous['schema'] == v3_lock.SCHEMA:
        _, facts_seq, locale_seq, _ = lock_order_from_doc(reviewed)
        old_inputs = {k: v for k, v in previous.items() if k not in v3_lock.ADOPTION_PINS}
        require(compare_against_existing(patch, facts_seq, locale_seq, old_inputs, 'active') is None,
                "Refusing owner sequence downgrade")
    checks = receipt['verifications']
    require(receipt['schema'] == 'pobr-patch-sync-receipt/v1' and receipt['mode'] == 'formal'
            and receipt['selection'] == 'locked-replay' and receipt['strict_pack'] is True and receipt['passed'] is True
            and receipt['target'] == reviewed['target'] and receipt['locale'] == reviewed['locale'],
            "Adoption requires a successful strict replay of the reviewed lock")
    for key in ('snapshot_integrity', 'web_pack_verify', 'display_audit', 'l2'):
        require(checks[key]['ran'] is True and checks[key]['passed'] is True, f"Missing successful {key} evidence")
    require(checks['l2']['report_valid'] is True and checks['l2']['l2_zero_diff'] is True,
            "Numeric changes need a separately reviewed L2 migration")
    receipt_baseline = checks['l2'].get('baseline_snapshot')
    validate_pin(receipt_baseline)
    if baseline_snapshot is not None:
        require(receipt_baseline == baseline_snapshot,
                "L2 receipt does not match current examples/output-snapshot.json")
    for key in ('facts', 'locale', 'compat_seed'):
        entry = reviewed['inputs'][key] if key != 'compat_seed' else reviewed[key]
        require(all(receipt['inputs'][key][k] == entry[k] for k in ('bytes', 'sha256')), f"Different reviewed {key}")
    full = receipt['outputs']['full_snapshot']
    validate_pin(full['manifest'])
    for key, value in (('runtime_identity', full['runtime_identity']),
                       ('release_id', receipt['outputs']['web_pack']['release_id'])):
        require(isinstance(value, str) and v3_lock.HEX64_RE.fullmatch(value), f"Invalid replay {key}")
    doc = copy.deepcopy(reviewed)
    if 'test_fixtures' in previous:
        require(reviewed.get('test_fixtures', previous['test_fixtures']) == previous['test_fixtures'],
                "Patch adoption must not replace the independent fixture pin")
        doc['test_fixtures'] = copy.deepcopy(previous['test_fixtures'])
    v3_lock.validate_active(doc)
    return doc


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('replay', type=Path, help='strict formal patch:sync output with display and zero-diff L2 evidence')
    args = parser.parse_args()
    run = v3_lock.safe_cache_path(ROOT, args.replay, must_not_exist=False)
    paths = [ROOT / 'pipeline/data.lock.json', ROOT / 'data/CURRENT', ROOT / 'web/src/lib/configGameRelevance.json']
    originals = [regular(path) for path in paths]
    review_path = ROOT / 'pipeline/data.lock.v3.json'
    review_raw = regular(review_path)
    snapshot_path = ROOT / 'examples/output-snapshot.json'
    snapshot_raw = regular(snapshot_path)
    baseline_pin = {'bytes': len(snapshot_raw), 'sha256': bundle.sha256(snapshot_raw)}
    require(regular(run / 'data.lock.v3.json') == review_raw, 'Replay differs from the tracked review lock')
    receipt = bundle.decode(regular(run / 'build-receipt.json'))
    old = bundle.decode(originals[0]); reviewed = bundle.decode(review_raw)
    require(originals[1] == (old['target']['game_patch'] + '\n').encode(), 'Active lock disagrees with CURRENT')
    doc = adoption_lock(old, reviewed, receipt, baseline_snapshot=baseline_pin)
    version = reviewed['target']['game_patch']
    full = receipt['outputs']['full_snapshot']
    release_id = receipt['outputs']['web_pack']['release_id']
    pinned(regular(run / 'data' / version / 'manifest.json'), full['manifest'])
    require(bundle.data_inputs(run / 'data', version)[1] == full['runtime_identity'], 'Replay snapshot changed')
    runtime_pack.read_release(run / 'web-pack', release_id)
    relevance = pinned(regular(run / 'configGameRelevance.json'), receipt['outputs']['config_relevance'])
    new = [encoded(doc), (version + '\n').encode(), relevance]
    with data_snapshot.workspace_lock(ROOT):
        require(regular(review_path) == review_raw and regular(snapshot_path) == snapshot_raw
                and [regular(p) for p in paths] == originals,
                'Tracked inputs changed during adoption')
        changed = []
        try:
            for i, (path, content) in enumerate(zip(paths, new, strict=True)):
                if originals[i] != content:
                    replace_atomically(path, content)
                    changed.append(i)
        except OSError:
            for i in reversed(changed):
                replace_atomically(paths[i], originals[i])
            raise
    print(f'Prepared tracked adoption for {version} '
          f'(manifest={full["manifest"]["sha256"][:12]}, '
          f'runtime_identity={full["runtime_identity"][:12]}, '
          f'release_id={release_id[:12]}); '
          'run data:prepare and data:accept before submitting.')


if __name__ == '__main__':
    main()
