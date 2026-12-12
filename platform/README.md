# Platform shells

Each OS-specific desktop UI and OS integration belongs in its own subdirectory. Swift and C++ shells call shared Rust use cases through a versioned C ABI; the GTK shell uses the same versioned command contract through a safe in-process Rust client. Each shell owns native presentation, accessibility, dialogs, OS lifecycle, and packaging integration. Keep shared product behavior out of these directories.
