# Rust Synthetic Game Pack

A hand-crafted test snapshot for offline unit tests. Its skills, items, 20-node mini passive tree, and translations (using synthetic names such as Moonbolt, Crag Slam, Echoing Lesson, and Moonlit gear) are invented rather than extracted from game releases or PoB2. Type names, modifier syntax, and JSON schemas match the real engine contracts being tested. Monster stats follow an artificial arithmetic progression so low- vs. high-level differences exercise hit chance, ailments, minions, and incoming-damage calculations.

Rust library tests read `manifest.json` and the relevant domain files through the production loader. Fixtures cover skill/support compatibility, item and passive references, life changes from allocated nodes, modifier scoping, and multilingual template round-trips; WASM unit tests also use this pack to test data switching and affix caches. Select it explicitly in test code only—never reference it in `data/CURRENT` or release locks.

After editing any JSON file here, update its SHA-256 digest in `manifest.json` (e.g. `sha256sum base/passive_tree.json`), and register paths/digests when adding domains or locales. Add only inputs directly observed by assertions; keep real-skill and real-locale assertions in `real_data` integration targets instead of duplicating them here.
