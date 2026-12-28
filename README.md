# PoBR

PoBR is a Path of Exile 2 build workbench. Import a character, select a skill and encounter, then compare equipment, supports or passive routes. The Web app, CLI and TypeScript SDK use the same Rust engine.

[Open the live app](https://pobr.win) · [User guide](docs/user-guide.md) · [Downloads](https://github.com/ackness/pobr/releases) · [Build from source](docs/developer-guide.md)

The live site follows stable releases. The [first v0.2 release candidate](https://github.com/ackness/pobr/releases/tag/v0.2.0-rc.1) is available for local use. Earlier releases use different commands and data formats. Read the [migration notes](CHANGELOG.md#unreleased) before upgrading. Source builds now use one [PoBR Data](https://github.com/ackness/pobr-data) archive for the engine, catalogs, languages and artwork.

## Try it

In the Web app, paste a PoB2 code into **Overview** and press Ctrl+Enter or ⌘+Enter. Review the selected weapon set, skill group and enemy settings. Open **Calcs** to inspect contributions and missing mechanics. Workspaces stay in this browser by default. Back up the library before replacing a stage or changing devices.

For a local calculation, unpack the matching CLI and data archives from one v0.2 release. Run these commands in the directory containing the extracted files.

```sh
./pobr --version
./pobr doctor --pack game-pack.json
./pobr calc -b '{"base_life":1234}' --metrics max_life --json
./pobr --skill session | ./pobr serve --stdio
```

For game IDs, use `POBR_PACK` or `--pack`. The [CLI guide](docs/user-guide.md#use-the-cli) covers import, output limits, batch evaluation and exit codes. Run `./pobr --skill list --json` to discover available help topics.

**Read the coverage report before comparing DPS.** A partial result can omit effects that need an observed trigger rate, a combat state or additional game data. Check `complete`, `coverage_gate.unsupported` and `coverage_gate.ambiguous`. Match the scenario and damage components before comparing another calculator's output.

## Contribute

- [Developer guide](docs/developer-guide.md) covers setup, tests, sessions and the SDK.
- [Web guide](web/README.md) explains local calculation, network requests and hosting.
- [Data ownership](docs/cross-repo-guide.md) describes how client facts, translations and art reach the engine.
- [Release guide](RELEASING.md) covers verification, packaging, deployment and recovery.

Report bugs with a minimal synthetic example. Remove personal build codes, paths, account names, share links and credentials. Use [private reporting](https://github.com/ackness/pobr/security/advisories/new) for security issues.

PoBR code is available under the [MIT license](LICENSE). Game data and artwork remain the property of their respective owners.
