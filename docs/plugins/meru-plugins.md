# meru plugins

meru uses winc's existing plugins framework and accepts declarative plugins. The [manifest schema](./plugin.schema.json) defines the plugin’s metadata and contributions. The [registration schema](./registration.schema.json) defines how the registry pins the source.

from the `plugin.schema.json`, these are mandatory:
```json
{
  "manifestVersion": 1,
  "type": "declarative",
  "id": "acme.example",
  "name": "Example",
  "version": "1.0.0",
  "winc": ">=0.2.713",
  "license": "MIT"
}
```

| Field | Rule |
| --- | --- |
| `manifestVersion` | Integer `1`. Registry rejects missing and unknown versions. |
| `type` | `declarative`. Declare features in `contributes` and omit top-level `main`. The `code` type is reserved and excluded from v1 registration. |
| `id` | Globally unique. Use at least two dot-separated segments of lowercase letters, digits, `_` or `-`. The `winc.*` namespace belongs to official plugins. |
| `name` | Non-empty display name. |
| `version` | SemVer matching the registration exactly. |
| `winc` | Comma-separated version constraints. All must match. Use `>=`, `>`, `<=`, `<` or `=` with a full SemVer. A bare version requires an exact match. |
| `license` | Non-empty license declaration, at most 512 characters. Use an SPDX expression when available. |

Optional fields include `description`, `permissions`, `platforms`, `requires`, `categories` and `contributes`. Each contribution type must appear in the schema. Registry stores the original manifest in the plugin details. The index lists `categories` as written, and the Plugins page of Winc filters by them.

The registry uses the [MIT License](../../LICENSE). Each plugin includes its own non-empty UTF-8 `LICENSE` file of at most 1 MiB and all required third-party notices. Plugins in one repository can use different licenses. Keep the license text consistent with the manifest.
List authors explicitly in the registration. Repository ownership and commit history alone do not establish authorship.


## Identity and distribution

Each registration pins a directory to a full commit SHA. Published versions cannot change file contents. A repository rename preserves identity when both GitHub IDs match. A transfer requires proof of authorization, the previous IDs and a higher version.

```md
1. Put `plugin.json`, `README.md`, `LICENSE` and all referenced files in `plugins/<directory>/` in a public GitHub repository. Use the [v1 declarative manifest](../docs/plugins/README.md).
2. Merge the plugin into the default branch and copy the full commit SHA.
3. Open one PR per plugin in this repository. Add `plugins/<id>.toml` and link the upstream commit. Describe the commands, permissions and tools the plugin needs.
```

meru reads a trusted `index.json` (16 MiB maximum), downloads the pinned GitHub source archive and verifies the [file digest](../publication.md#catalog-format) for `source.path`. Only that directory is installed. No separate GitHub Release or package upload is required. Reject unsafe paths, duplicate files, links and digest mismatches. Verify `detailSha256` before using a separate detail file.
Also see - [register-plugin.md](./register-plugin.md).

## Validation

- Registry checks repository identity, commit history, version consistency, manifest structure, required files, translations and references to themes, grammar fragments, snippets, interface languages, file icons and button icons. It verifies catalog and file digests without running plugin commands.
- Maintainers review the source, license, commands, permissions and external dependencies.
- meru checks runtime constraints, compatibility and local tools when loading a plugin.
