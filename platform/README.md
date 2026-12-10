# Platform shells

Each OS-specific desktop UI and OS integration belongs in its own subdirectory. The shell calls shared Rust use cases through a versioned C ABI and owns native presentation, accessibility, dialogs, OS lifecycle, and packaging integration. Keep shared product behavior out of these directories.
