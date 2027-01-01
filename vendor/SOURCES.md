# Vendored Rime runtime and Chinese input data

Retrieved 2026-11-24 for the native Windows x64 Clay TSF prototype. Original
archives remain in `downloads/`; extracted upstream files and derived configuration
are kept separate. `SHA256SUMS.txt` records the exact local artifacts.

## Runtime: official librime 1.17.0

Release: <https://github.com/rime/librime/releases/tag/1.17.0>

| Original asset | SHA-256 |
| --- | --- |
| [rime-33e7814-Windows-msvc-x64.7z](https://github.com/rime/librime/releases/download/1.17.0/rime-33e7814-Windows-msvc-x64.7z) | `7478C7CAA4FF6B37DE86DABA1F7CE4A994A4F5BA24872A820FB2B3A9B01FED15` |
| [rime-deps-33e7814-Windows-msvc-x64.7z](https://github.com/rime/librime/releases/download/1.17.0/rime-deps-33e7814-Windows-msvc-x64.7z) | `9EF5608D8A54FF52BBAD7A9B4128DE42B232F8E3DD1F5FD3BFF42A0B1BACD7E8` |
| Extracted `rime/dist/lib/rime.dll` | `86B4C7357D4C6D293CE5589B234D8859CA2AC30923A03BEDFA3926EEAF97FB0B` |

Core source revision is `33e7814`; retained release metadata is
`rime/version-info.txt`. The unmodified matching C ABI header is
`rime/rime_api.h`, obtained from
<https://raw.githubusercontent.com/rime/librime/1.17.0/src/rime_api.h>.
Core license: BSD-3-Clause, retained as `rime/LICENSE.txt` and
`rime-data/licenses/librime-BSD.txt`.

`dumpbin /DEPENDENTS rime.dll` reports **only** `dbghelp.dll`, `KERNEL32.dll`,
and `USER32.dll`. These are Windows system libraries. This specific MSVC x64
release does not require any separate vendor dependency DLL or a separate VC
runtime DLL. The dependency archive's `bin/` contains OpenCC command-line tools,
not required DLLs. Do not package its static `.lib` files as runtime dependencies.

The official binary includes these plugins (even though Clay's minimal schema
does not activate them):

| Plugin | Revision | Source / retained license |
| --- | --- | --- |
| librime-lua | `ec52e48` | BSD-3-Clause; <https://github.com/hchunhui/librime-lua/tree/ec52e48>, `licenses/librime-lua-LICENSE.txt` |
| librime-octagram | `dfcc151` | **GPL-3.0**; <https://github.com/lotem/librime-octagram/tree/dfcc151>, `licenses/librime-octagram-LICENSE.txt` |
| librime-predict | `920bd41` | BSD-3-Clause; <https://github.com/rime/librime-predict/tree/920bd41>, `licenses/librime-predict-LICENSE.txt` |

The complete prebuilt DLL must **not** be represented as purely BSD/MIT: it
contains the GPL-3.0 octagram plugin. Keeping a plugin unused in Clay's schema
does not remove its code from this DLL. This local development prototype retains
the original artifact and notices; before any onward binary distribution, review
the combined work's licensing and corresponding-source obligations or build a
runtime without that plugin. The source links here document provenance, not a
claim that merely linking to upstream always fulfills a distributor's obligations.

## Unmodified upstream linguistic data

These repositories' raw `master` files were downloaded; the corresponding
retrieval-time revisions are recorded below. Exact downloaded bytes are hashed
in `SHA256SUMS.txt`; all original author/license notices remain alongside data.

| Source | Revision | Files |
| --- | --- | --- |
| [rime-luna-pinyin](https://github.com/rime/rime-luna-pinyin/tree/84685a7e7793e43278ca29368977b79d74d37a03) | `84685a7e7793e43278ca29368977b79d74d37a03` | `luna_pinyin.dict.yaml`, original `luna_pinyin.schema.yaml`, `pinyin.yaml`, `luna-pinyin-LICENSE`, `luna-pinyin-AUTHORS` |
| [rime-prelude](https://github.com/rime/rime-prelude/tree/082425ea0684bca36474415d4a0e8db9b016487e) | `082425ea0684bca36474415d4a0e8db9b016487e` | `default.yaml`, `key_bindings.yaml`, `punctuation.yaml`, `symbols.yaml`, `prelude-LICENSE`, `prelude-AUTHORS` |
| [rime-essay](https://github.com/rime/rime-essay/tree/d95eeae056df429ecf993038c325a216f0b28c5b) | `d95eeae056df429ecf993038c325a216f0b28c5b` | `essay.txt`, `essay-LICENSE`, `essay-AUTHORS` |

The repositories distribute the above under LGPL-3.0; license texts and original
editable data are retained. `essay.txt` is **required** by Luna's
`use_preset_vocabulary: true`; omitting it yields incorrect rare-character
candidate ordering. The original dictionary comments acknowledge CC-CEDICT,
Android PinyinIME, Chewing, OpenCC, and other linguistic-data contributors.
Do not strip those notices when redistributing.

## Derived Clay schema (not an upstream file)

`rime-data/clay_pinyin.schema.yaml` is a new minimal derivative of the upstream
Luna schema, retained in editable source form and under the upstream LGPL-3.0.
It uses the unmodified Luna dictionary, Rime essay vocabulary, and OpenCC t2s;
the default mode is **simplified Chinese**, with **5 candidates per page**.
It deliberately removes stroke reverse-lookup and optional grammar/plugin
dependencies, retains full-pinyin spelling corrections and abbreviation rules,
and names its schema `clay_pinyin`. It pages candidates with `-` and `=` only,
without importing the default key bindings, so `.` after pinyin types 。
instead of turning the page. `default.custom.yaml` selects this schema
and disables shift-only ASCII mode switching. Neither file overwrites the
original `luna_pinyin.schema.yaml` or `default.yaml`.

## OpenCC data and dependency notices

`rime-data/opencc/*.{json,ocd2}` are unmodified files extracted from the official
dependency archive above, from OpenCC revision
`556ed22496d650bd0b13b6c163be9814637970ae`. Source:
<https://github.com/BYVoid/OpenCC/tree/556ed22496d650bd0b13b6c163be9814637970ae>.
License: Apache-2.0. The schema's actual minimal conversion dependency is
`opencc/t2s.json`, `opencc/TSPhrases.ocd2`, and `opencc/TSCharacters.ocd2`;
the complete official OpenCC data directory is retained to avoid partial presets.

Original dependency/plugin notices are retained under `rime-data/licenses/`:

| Dependency | Source revision | License notice |
| --- | --- | --- |
| glog | `7b134a5c82c0c0b5698bb6bf7a835b230c5638e4` | `glog-BSD.txt` |
| leveldb | `99b3c03b3284f5886f9ef9a4ef703d57373e61be` | `leveldb-BSD.txt` |
| marisa-trie | `3e87d53b78e15f2f43783d5e376561a8c9722051` | `marisa-BSD.txt` |
| yaml-cpp | `2f86d13775d119edbb69af52e5f566fd65c6953b` | `yaml-cpp-MIT.txt` |
| OpenCC | `556ed22496d650bd0b13b6c163be9814637970ae` | `OpenCC-Apache-2.0.txt` |
| darts-clone | official dependency archive's header notice | `COPYING.darts-clone` |
| utf8cpp | upstream license | `utf8cpp-LICENSE.txt` |
| Lua | <https://www.lua.org/license.html> | `lua-LICENSE.txt` (original HTML) |

Full LGPL-3.0 and its GPL-3.0 base license are also retained. The third-party
source repositories and revision links above provide the corresponding source;
the local Rust adapter remains a separate crate and dynamically loads `rime.dll`.

## Native deployment layout

Package `rime/dist/lib/rime.dll` next to `clay_tip.dll`. Copy **all** of
`rime-data/` to the installed `data/` directory, preserving `opencc/`, source
schemas/dictionaries, author notices, and `licenses/`. Copy this provenance file
and `SHA256SUMS.txt` with the release. Run `clay-rime-setup` against those installed
directories before registering/enabling the TIP, so first-run dictionary
compilation does not block a target application's TSF activation.
