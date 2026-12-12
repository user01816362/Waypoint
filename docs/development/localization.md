# Localization

This guide records the localization resource conventions for Waypoint’s three native desktop shells. It describes the macOS resource setup, the Linux gettext implementation, and the Windows resource approach. This Linux change does not alter the other platform shells.

## Resource ownership

Each shell owns the strings presented by its native UI and loads them through that platform’s resource system. Keep translation resources near the shell that consumes them. Shared Rust use cases should return stable error codes and structured values rather than translated prose; each shell can then present the same state using its native localization resources.

Do not localize protocol field names, enum values, serialized identifiers, file formats, SF Symbols, URLs, or paths. Translate labels and descriptions at the presentation boundary. Keep dynamic values as separate arguments and use positional placeholders when a sentence may need a different word order in another language.

## macOS: Swift Package Manager resources

The SwiftPM executable target declares `defaultLocalization: "en"` and processes its `Resources` directory. Its source locale table lives at:

```text
platform/macos/Sources/Waypoint/Resources/en.lproj/Localizable.strings
```

SwiftPM generates `Bundle.module` for targets that declare resources. The macOS shell resolves keys through that package bundle; it must not assume the resource bundle’s installed path or rely on the app’s main bundle. Add another locale as a matching `<locale>.lproj/Localizable.strings` directory while keeping key names stable. Apple documents both package localization and resource-bundle access in [Localizing Package Resources](https://developer.apple.com/documentation/xcode/localizing-package-resources) and [Bundling Resources with a Swift Package](https://docs.swift.org/swiftpm/documentation/packagemanagerdocs/bundlingresources/).

For an Xcode-managed app target, Apple’s [String Catalog](https://developer.apple.com/documentation/Xcode/localizing-and-varying-text-with-a-string-catalog) is its current catalog-based workflow. Waypoint’s macOS shell is presently a SwiftPM executable, so this implementation uses the SwiftPM `.lproj` resource layout rather than assuming an Xcode project or catalog build phase.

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

`POTFILES.in` lists Rust sources for extraction and `LINGUAS` lists `en`. GNU gettext 0.24 or newer supports Rust source files. From `platform/linux`, refresh catalogs with:

```sh
xgettext --language=Rust --from-code=UTF-8 \
  --keyword=gettext --keyword=ngettext:1,2 \
  --package-name=Waypoint --package-version=0.1.0 \
  --msgid-bugs-address=https://github.com/user01816362/Waypoint/issues \
  --output=po/waypoint.pot $(cat po/POTFILES.in)
msgmerge --update --backup=none po/en.po po/waypoint.pot
msgfmt --check --check-header --check-format \
  --output-file=/dev/null po/en.po
```

The call sites use `gettext` and `ngettext`; plural strings are kept as plural catalog entries. Named placeholders in dynamic messages must be preserved and can be reordered by translators. GNU’s Rust extractor marks these entries for Rust-format checking, so `msgfmt --check-format` checks placeholder syntax and matching names.

At startup the Linux shell binds the `waypoint` domain and UTF-8 output codeset before the GTK application runs. GTK initializes the process locale from the user’s system locale before the activation callback builds translated widgets. The shell does not call `gettextrs::setlocale` or `TextDomain::init`: RustSec advisory RUSTSEC-2026-0244 identifies the pre-0.8 `setlocale` API and `TextDomain::init` as unsound because they access process environment without synchronization; the APIs were marked unsafe in 0.8.0. The Linux shell uses gettext-rs 0.9.0 and avoids those global-locale APIs.

Package compiled catalogs at `share/locale/<locale>/LC_MESSAGES/waypoint.mo`; the runtime finds this directory relative to the installed executable prefix. `WAYPOINT_LOCALEDIR` can override it for development or a nonstandard bundle layout. Linux package creation compiles each catalog listed in `LINGUAS` and places it beside the binary's locale directory in both portable package formats. English is the only locale included in the current release source. Adding a language requires a matching `.po` file and an entry in `LINGUAS`.

GTK’s Rust book covers [internationalization with gettext](https://gtk-rs.org/gtk4-rs/stable/latest/book/i18n.html); the [GNU gettext manual](https://www.gnu.org/software/gettext/manual/gettext.html) defines catalog extraction, plural forms, and compilation. The Linux package scripts compile the catalogs listed in `LINGUAS` and place them under `usr/share/locale` in both portable package formats. Hosted validation builds checksum-pinned GNU gettext 1.0 from the official source archive, regenerates the Rust message template into a temporary file, and compares its message set against both the checked-in template and English catalog. This avoids runner images whose packaged `xgettext` predates Rust extraction support and catches source changes that would otherwise leave the catalog set stale.

## Locale behavior and accessible text

- Follow the operating system’s chosen application locale by default. Waypoint’s stored `system` locale value is a machine setting, not a display string.
- Use each toolkit’s locale-aware plural facilities when count grammar changes. Do not construct translated sentences by concatenating English fragments.
- Use leading and trailing layout semantics instead of fixed left and right alignment. Test right-to-left layouts, bidirectional text, expansion, and mixed-script profile names.
- Localize accessible names, hints, dialog titles, and status announcements along with visible labels. Icons do not replace accessible text.
- Preserve translators’ ability to reorder placeholders. Avoid putting entire sentences into a sequence of interpolated fragments.
- Keep app-specific file names and serialized formats stable. A localized display name may differ from a stored ID or filename.

Apple documents [SwiftUI layout direction](https://developer.apple.com/documentation/swiftui/layoutdirection); GTK provides locale direction and bidirectional text through [GTK locale direction](https://docs.gtk.org/gtk4/func.get_locale_direction.html) and [Pango bidirectional text](https://docs.gtk.org/Pango/pango_bidi.html); Microsoft documents [right-to-left layout guidance](https://learn.microsoft.com/en-us/windows/uwp/design/globalizing/adjust-layout-and-fonts--and-support-rtl).

## API limitations and known boundary

Gettext uses process-global locale and text-domain state. Waypoint binds one domain at process startup and follows the operating-system locale; a runtime language switch or simultaneous per-window locales are not supported. Restart Waypoint after changing the system locale. The settings schema’s `locale` value remains `system` rather than being rewritten to English.

The shared Rust FFI currently returns human-readable English error messages with coarse error codes. The Linux shell keeps those messages intact because matching/translating error prose would be brittle and could hide recovery detail. Full shell-localized operation errors require stable, specific error codes and structured arguments from the shared core. Operating-system error details supplied by `std::io::Error` may also remain in the host’s language, while the surrounding Waypoint message is translated.

## Current macOS scope and known boundary

The macOS shell externalizes its visible labels, help text, accessibility labels, and shell-owned status and error messages into `Localizable.strings`. The English resource is the default locale. The shell follows the operating-system locale; an in-app language selector is not implemented.

The current Rust FFI response includes a stable error code and a human-readable message, but operation failures currently share a coarse code. The shell preserves that core-provided detail so it does not hide recovery context. Translating those messages correctly requires the shared core to return sufficiently specific stable codes plus structured arguments; do not translate error text by matching English sentences.

## Sources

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
