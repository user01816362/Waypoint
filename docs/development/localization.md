# Localization

This guide records the localization resource conventions and CI verification gates for Waypoint's three native desktop shells: macOS SwiftPM `.lproj` tables, Windows WinUI `.resw` resources, and Linux GNU gettext catalogs.

## Resource ownership

Each shell owns the strings presented by its native UI and loads them through that platform's resource system. Keep translation resources near the shell that consumes them. Shared Rust use cases return stable error codes, activity event codes, and structured values rather than translated prose; each shell presents the same state using its native localization resources.

Do not localize protocol field names, enum values, serialized identifiers, file formats, SF Symbols, URLs, or paths. Translate labels and descriptions at the presentation boundary. Keep dynamic values as separate arguments and use positional placeholders when a sentence may need a different word order in another language.

## macOS: Swift Package Manager resources

The SwiftPM executable target declares `defaultLocalization: "en"` and processes its `Resources` directory. Its source locale table lives at:

```text
platform/macos/Sources/Waypoint/Resources/en.lproj/Localizable.strings
```

SwiftPM generates `Bundle.module` for targets that declare resources. The macOS shell resolves keys through that package bundle; it must not assume the resource bundle's installed path or rely on the app's main bundle. Add another locale as a matching `<locale>.lproj/Localizable.strings` directory while keeping key names stable. Apple documents both package localization and resource-bundle access in [Localizing Package Resources](https://developer.apple.com/documentation/xcode/localizing-package-resources) and [Bundling Resources with a Swift Package](https://docs.swift.org/swiftpm/documentation/packagemanagerdocs/bundlingresources/).

The macOS shell externalizes its visible labels, help text, accessibility labels, and shell-owned status and error messages into `Localizable.strings`. English is the default locale, and the shell follows the operating-system locale without an in-app language selector.

For an Xcode-managed app target, Apple's [String Catalog](https://developer.apple.com/documentation/Xcode/localizing-and-varying-text-with-a-string-catalog) is its current catalog-based workflow. Waypoint's macOS shell is presently a SwiftPM executable, so this implementation uses the SwiftPM `.lproj` resource layout rather than assuming an Xcode project or catalog build phase.

## Windows: WinUI resource files

Use Windows App SDK resource management with `.resw` files grouped by BCP 47 language tag, for example:

```text
platform/windows/Strings/en-US/Resources.resw
```

Resolve UI strings through WinUI resource APIs and `ms-resource:` references. Keep the resource key stable across locales and leave protocol values in Rust/FFI data unchanged. Microsoft documents [localizing WinUI 3 apps](https://learn.microsoft.com/en-us/windows/apps/winui/winui3/localize-winui3-app) and the Windows App SDK resource system in [Localize strings](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/mrtcore/localize-strings).

## Linux: gettext catalogs

The GTK shell uses `gettext-rs` with its `gettext-system` feature. On glibc/musl Linux targets this uses the system gettext implementation instead of statically building GNU gettext; release images therefore need the matching gettext runtime available. Catalog sources are kept with the shell:

```text
platform/linux/po/POTFILES.in
platform/linux/po/LINGUAS
platform/linux/po/waypoint.pot
platform/linux/po/en.po
```

`platform/linux/po/POTFILES.in` currently lists **49** Rust source files for extraction, and `LINGUAS` lists `en`. Register any new GTK `.rs` file that calls `gettext` or `ngettext` in `POTFILES.in`. GNU gettext 0.24 or newer supports Rust source files; hosted validation builds checksum-pinned **GNU gettext 1.0** from the official source archive to avoid runner packages that predate Rust extraction and runs the exact catalog check from [`.github/workflows/build.yml`](../../.github/workflows/build.yml):

```sh
set -euo pipefail
cd platform/linux
sources=()
while IFS= read -r source; do
  [[ -z "$source" ]] || sources+=("$source")
done < po/POTFILES.in
xgettext --language=Rust --from-code=UTF-8 \
  --keyword=gettext --keyword=ngettext:1,2 \
  --package-name=Waypoint \
  --output="$RUNNER_TEMP/waypoint-current.pot" "${sources[@]}"
msgmerge --quiet --no-fuzzy-matching --no-location \
  --output-file="$RUNNER_TEMP/waypoint-template.po" \
  po/en.po po/waypoint.pot
msgcmp "$RUNNER_TEMP/waypoint-template.po" "$RUNNER_TEMP/waypoint-current.pot"
msgmerge --quiet --no-fuzzy-matching --no-location \
  --output-file="$RUNNER_TEMP/waypoint-en.po" \
  po/en.po "$RUNNER_TEMP/waypoint-current.pot"
msgcmp "$RUNNER_TEMP/waypoint-en.po" "$RUNNER_TEMP/waypoint-current.pot"
msgfmt --check --check-header --check-format \
  --output-file=/dev/null "$RUNNER_TEMP/waypoint-en.po"
```

When adding or changing strings, regenerate `po/waypoint.pot` with `xgettext`, update `po/en.po` with `msgmerge --update --backup=none`, and run the validation commands above. The call sites use `gettext` and `ngettext`; plural strings are kept as plural catalog entries. Named placeholders in dynamic messages must be preserved and can be reordered by translators. GNU's Rust extractor marks these entries for Rust-format checking, so `msgfmt --check-format` checks placeholder syntax and matching names.

At startup the Linux shell binds the `waypoint` domain and UTF-8 output codeset before the GTK application runs. GTK initializes the process locale from the user's system locale before the activation callback builds translated widgets. The shell does not call `gettextrs::setlocale` or `TextDomain::init`: RustSec advisory RUSTSEC-2026-0244 identifies the pre-0.8 `setlocale` API and `TextDomain::init` as unsound because they access process environment without synchronization; the APIs were marked unsafe in 0.8.0. The Linux shell uses `gettext-rs` 0.9.0 and avoids those global-locale APIs.

The Linux packaging script compiles each catalog listed in `LINGUAS` with `msgfmt` and installs it at `usr/share/locale/<locale>/LC_MESSAGES/waypoint.mo` inside `AppDir`, which is packaged into both `.AppImage` and `.tar.zst`; the runtime resolves that directory relative to the installed executable prefix (with `WAYPOINT_LOCALEDIR` available as a development override). English is the only locale currently included; adding another language requires a matching `.po` file and an entry in `LINGUAS`. GTK's Rust book covers [internationalization with gettext](https://gtk-rs.org/gtk4-rs/stable/latest/book/i18n.html), and the [GNU gettext manual](https://www.gnu.org/software/gettext/manual/gettext.html) defines extraction, plural forms, and compilation.

## Error and activity code verification

The `validate` job in [`.github/workflows/build.yml`](../../.github/workflows/build.yml) runs two cross-platform parity gates across all three native shells:

| Gate | Scope | Native shell coverage verified |
|---|---|---|
| `python3 .github/scripts/check_error_resources.py` | **29** manager error codes extracted from `crates/desktop-ffi/src/protocol/errors.rs` and `crates/desktop-ffi/src/**/*.rs` | macOS `manager.error.<code>` in `Localizable.strings`, Windows `ManagerError_<code>` in `Resources.resw`, and Linux match arms in `platform/linux/src/errors.rs` |
| `python3 .github/scripts/check_activity_resources.py` | **91** registered user-visible activity codes in `KNOWN_ACTIVITY_CODES` (`crates/desktop-ffi/src/protocol/activity.rs`, excluding internal `"activity_cleared"`) with 1:1 Rust emission parity | macOS `activity.event.<code>` in `Localizable.strings`, Windows `platform/windows/Activity/Diagnostics.cpp` plus **103** verified `Activity*` keys in `Resources.resw` (91 event titles, `ActivityUnknownOperation`, 8 component labels, and 3 level labels), and Linux `platform/linux/src/activity/events.rs` |

Run `python3 .github/scripts/check_activity_resources.py --rust-only` when validating Rust emission-to-registry parity independently of the desktop shells.

All three shells map manager error codes to localized messages and provide a localized fallback for unclassified failures while keeping raw diagnostic details in the Rust response for diagnostic tooling. Because `crates/desktop-ffi/src/protocol/errors.rs` still classifies several legacy errors from English text, update and test the code mapping whenever an existing Rust error message changes.

## Locale behavior and accessible text

- Follow the operating system's chosen application locale by default. Waypoint's stored `system` locale value is a machine setting, not a display string.
- Use each toolkit's locale-aware plural facilities when count grammar changes. Do not construct translated sentences by concatenating English fragments.
- Use leading and trailing layout semantics instead of fixed left and right alignment. Test right-to-left layouts, bidirectional text, expansion, and mixed-script preset (stored `profile`) names.
- Localize accessible names, hints, dialog titles, and status announcements along with visible labels. Icons do not replace accessible text.
- Preserve translators' ability to reorder placeholders. Avoid putting entire sentences into a sequence of interpolated fragments.
- Keep app-specific file names and serialized formats stable. A localized display name may differ from a stored ID or filename.

Apple documents [SwiftUI layout direction](https://developer.apple.com/documentation/swiftui/layoutdirection); GTK provides locale direction and bidirectional text through [GTK locale direction](https://docs.gtk.org/gtk4/func.get_locale_direction.html) and [Pango bidirectional text](https://docs.gtk.org/Pango/pango_bidi.html); Microsoft documents [right-to-left layout guidance](https://learn.microsoft.com/en-us/windows/uwp/design/globalizing/adjust-layout-and-fonts--and-support-rtl).

## API limitations and known boundary

Gettext uses process-global locale and text-domain state. Waypoint binds one domain at process startup and follows the operating-system locale; a runtime language switch or simultaneous per-window locales are not supported. Restart Waypoint after changing the system locale. The settings schema's `locale` value remains `system` rather than being rewritten to English.

## Sources

Repository scripts and workflows verified on 2026-12-16:

- [`.github/scripts/check_error_resources.py`](../../.github/scripts/check_error_resources.py)
- [`.github/scripts/check_activity_resources.py`](../../.github/scripts/check_activity_resources.py)
- [`.github/workflows/build.yml`](../../.github/workflows/build.yml)

External platform references:

- Apple, [Localizing Package Resources](https://developer.apple.com/documentation/xcode/localizing-package-resources).
- Apple, [Bundling Resources with a Swift Package](https://docs.swift.org/swiftpm/documentation/packagemanagerdocs/bundlingresources/).
- Apple, [Localizing and varying text with a String Catalog](https://developer.apple.com/documentation/Xcode/localizing-and-varying-text-with-a-string-catalog).
- Microsoft, [Localize a WinUI 3 app](https://learn.microsoft.com/en-us/windows/apps/winui/winui3/localize-winui3-app).
- Microsoft, [Localize strings with MRT Core](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/mrtcore/localize-strings).
- gtk-rs, [Internationalization](https://gtk-rs.org/gtk4-rs/stable/latest/book/i18n.html).
- GTK, [initialization and locale setup](https://docs.gtk.org/gtk4/initialization.html).
- gettext-rs, [crate documentation](https://docs.rs/crate/gettext-rs/latest).
- RustSec, [RUSTSEC-2026-0244: gettext-rs locale API unsoundness](https://rustsec.org/advisories/RUSTSEC-2026-0244.html).
- GNU gettext, [Rust source support and extraction](https://www.gnu.org/software/gettext/manual/html_node/Rust.html).
- GNU, [gettext manual](https://www.gnu.org/software/gettext/manual/gettext.html).
