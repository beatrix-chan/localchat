+++
title = "Documentation Theme Licenses"
weight = 4
+++

*Last Updated: 3rd December 2026*

The documentation site tracks the DevLab Zola theme as a git submodule at
`v1.4`, commit `6e9b53741a2e7c6a66b07146bca3203a38ee6258`.

- Theme source: [DevLab theme](https://codeberg.org/RiPetitor/devlab-theme/tree/6e9b53741a2e7c6a66b07146bca3203a38ee6258)
- Theme license: `docs/themes/devlab-theme/LICENSE` (MIT, copyright (c) 2026 RiPetitor)
- Theme notice mapping: `docs/themes/devlab-theme/THIRD_PARTY_NOTICES.md`
- Bundled notice files: `docs/themes/devlab-theme/static/vendor/devlab-notices/`

The root `NOTICE` preserves this theme license and the bundled vendor notice
obligations. The dependency inventory also records these materials because
they are checked-in documentation assets, not Cargo packages.

## Bundled vendor mappings

| Material | Version | License | Local notice or mapping | Exact public source |
|---|---:|---|---|---|
| beautiful-mermaid | `1.1.3` | MIT | `static/vendor/devlab-notices/beautiful-mermaid.txt` | [source](https://github.com/lukilabs/beautiful-mermaid/tree/65f4e0ab8c289e9691a9e5bc4f9eac7108cf449b) |
| elkjs | `0.11.1` | EPL-2.0 | `static/vendor/devlab-notices/elkjs.txt` | [source](https://github.com/kieler/elkjs/tree/572e73323791d05f09b0815ff639af2b67f202ab) |
| Eclipse Layout Kernel source linked by elkjs | `c831ba4613dfd6b0055851193956560351d2f907` | EPL-2.0 | `static/vendor/devlab-notices/elkjs.txt` | [source](https://github.com/eclipse-elk/elk/tree/c831ba4613dfd6b0055851193956560351d2f907) |
| entities | `7.0.1` | BSD-2-Clause | `static/vendor/devlab-notices/entities.txt` | [source](https://github.com/fb55/entities/tree/994259f32eba1c822c16da075656f745c493c560) |
| Lunr Languages | `1.22.0` | MPL-1.1 | `static/vendor/devlab-notices/lunr-languages.txt` | [source](https://github.com/MihaiValentin/lunr-languages/tree/41efd0e54bfd12e7ddee841ef9d80092d6aa785f) |
| ElasticLunr | `0.9.6` | MIT | `static/vendor/devlab-notices/elasticlunr.txt` | [source](https://github.com/weixsong/elasticlunr.js/tree/83b3d3538d0a9295e59806c48786d10a049bddf5) |
| Zola ElasticLunr integration | `v0.23.6` | MIT | `static/vendor/devlab-notices/elasticlunr.txt` | [source](https://github.com/getzola/zola/blob/v0.23.6/components/search/src/elasticlunr.min.js) |
| Tabler Icons | `3.48.0` | MIT | `static/vendor/devlab-notices/tabler-icons.txt` | [source](https://github.com/tabler/tabler-icons/tree/0239805680a36bab4e1070529b6744924402d804) |
| Simple Icons | `16.34.0` | CC0-1.0 | `static/vendor/devlab-notices/simple-icons.txt` and `simple-icons-disclaimer.txt` | [source](https://github.com/simple-icons/simple-icons/tree/dde88ab37611285a2bf1a7883c62be7e479794ba) |

The theme's `NOTICE.txt` is the local index for these mappings. Preserve each
listed license text, notice, disclaimer, copyright statement, and source
mapping when redistributing the bundled material. This page does not claim to
reproduce those license texts in full.
