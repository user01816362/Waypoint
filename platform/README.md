# Platform shells

Each OS-specific desktop UI and OS integration belongs in its own subdirectory. Swift and C++ shells call shared Rust use cases through a versioned C ABI; the GTK shell calls the same Rust application API directly. Each shell owns native presentation, accessibility, dialogs, OS lifecycle, and packaging integration. Keep shared product behavior out of these directories.
