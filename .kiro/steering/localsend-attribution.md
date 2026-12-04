---
inclusion: auto
name: localsend-attribution
description: Attribution, declaration, license-compliance, and review requirements whenever LocalSend code, protocol material, documentation, examples, diagrams, assets, names, or branding may be consulted or reused.
---

# LocalSend attribution and declaration

Load this guidance before consulting, adapting, copying, or documenting any LocalSend material. The ask-first boundary in `AGENTS.md` applies even when this file is not loaded.

## LocalSend attribution and declaration

LocalChat is inspired by LocalSend, an open-source cross-platform file-sharing application. LocalChat is not a reproduction, fork, or complete reimplementation of LocalSend. However, any use of LocalSend source code, protocol specifications, documentation, examples, diagrams, naming, or other copyrighted material must be clearly declared and properly attributed.

LocalSend is licensed under the Apache License, Version 2.0. Respect its license, copyright notices, attribution notices, and the work of its original developer and contributors.

### `DECLARATION.md` requirement

Maintain two declaration files:

```text
/DECLARATION.md
/docs/content/legal/DECLARATION.md
```

Both files must be kept synchronized in substance. The root file is the authoritative project-level declaration; the documentation copy must present the same information in a user- and contributor-facing form.

Each `DECLARATION.md` must state:

1. That LocalChat is inspired by LocalSend.
2. That LocalChat is an independent project and is not affiliated with, endorsed by, or an official product of the LocalSend project or its maintainers.
3. Which LocalSend materials, if any, were referenced, adapted, or copied.
4. The exact source repository, commit, tag, release, or documentation version used.
5. The license under which each referenced LocalSend asset was obtained.
6. The nature and scope of any adaptation or modification.
7. Any retained copyright, license, attribution, or trademark notices.
8. Any LocalSend code that was copied directly, including its original file path and license header.
9. Any LocalSend protocol concepts, message formats, documentation wording, diagrams, or examples that were adapted.
10. A clear statement when no LocalSend code or copyrighted material was copied.

### Required declaration format

Use this structure in both declaration files:

```markdown
# LocalSend Declaration

LocalChat is inspired by LocalSend, an open-source cross-platform file-sharing application.

LocalChat is an independent project. It is not affiliated with, endorsed by, or an official product of LocalSend or its maintainers.

## Inspiration

Describe the ideas or user experience inspired by LocalSend. Do not imply that LocalSend endorses, contributes to, or is responsible for LocalChat.

Example:

- LocalChat’s local-network file-sharing concept is inspired by LocalSend.
- LocalChat uses its own protocol, server, clients, user interface, and implementation.

## Referenced LocalSend materials

| Material | Source | Version / commit | License | How it is used | Changes or adaptations |
|---|---|---|---|---|---|
| Example: LocalSend protocol documentation | [https://github.com/localsend/protocol](https://github.com/localsend/protocol) | Commit SHA or release | Apache-2.0 | Reviewed for discovery and transfer design context | No text copied; concepts independently implemented |
| Example: LocalSend source file | [https://github.com/localsend/localsend/blob/main/path/to/file](https://github.com/localsend/localsend/blob/main/path/to/file) | Commit SHA | Apache-2.0 | Copied/adapted function or module | Describe exact changes |

If no LocalSend material has been copied, adapted, or directly referenced, state:

> No LocalSend source code, documentation text, protocol text, diagrams, or other copyrighted material has been copied, adapted, or directly referenced in this project. LocalChat is inspired by LocalSend’s general concept only.

## Copied or adapted code

For every copied or adapted LocalSend file, record:

- Original repository URL
- Original file path
- Original license and copyright notice
- Exact commit, tag, or release used
- Destination path in LocalChat
- Whether the code was copied verbatim, minimally adapted, or substantially rewritten
- A description of every modification
- The reason for reuse
- The license compatibility decision

Do not copy LocalSend code without recording it here.

## Protocol and documentation references

Record any LocalSend protocol concepts, REST endpoint designs, message schemas, documentation wording, diagrams, examples, or technical approaches that influenced LocalChat.

Distinguish clearly between:

- **Inspiration:** a general idea or user experience, with no copied expression.
- **Reference:** a specification or document was consulted.
- **Adaptation:** an idea, structure, wording, diagram, or example was modified.
- **Copy:** copyrighted material was reproduced, with or without changes.

## License compliance

LocalChat must comply with the Apache License, Version 2.0 for any LocalSend material it distributes, adapts, or builds upon.

Requirements:

- Retain copyright, patent, trademark, and attribution notices from LocalSend source material
- Include a readable copy of applicable LocalSend attribution notices in a `NOTICE` file, source distribution, or another location permitted by Apache-2.0
- State significant changes made to LocalSend files
- Do not use LocalSend trademarks, logos, names, or branding in a way that implies endorsement or affiliation
- Do not present LocalChat as LocalSend, a LocalSend fork, or an official LocalSend client unless it legally and factually is one
- Review this declaration whenever new LocalSend material is referenced or incorporated

The Apache License, Version 2.0 defines derivative works and requires retention of copyright, patent, trademark, and attribution notices; if the original work includes a `NOTICE` file, its applicable attribution notices must remain readable in a permitted distribution location.

## Review procedure

Before merging a change that uses LocalSend material:

1. Identify the exact LocalSend source and license
2. Record the source, version, destination, and modifications in both declaration files
3. Add or preserve required license headers and attribution notices
4. Update `NOTICE` if applicable
5. Run documentation and license-compliance review
6. Confirm that the declaration accurately describes the change

If an agent cannot determine whether material is copied, adapted, or merely inspired, it must ask the maintainer before proceeding.
```
