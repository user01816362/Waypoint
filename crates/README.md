# Shared Rust crates

Keep shared domain and application behavior here. Add a package when it establishes a stable interface, a real dependency boundary, or a separately built artifact. Current packages are `compatibility` (fail-closed support matching), `domain` (validated product/profile types), and `profiles` (revisioned isolated profile storage and sharing). Catalogs, package transactions, app updates, runtime contracts, UI state, and diagnostics remain unimplemented.
