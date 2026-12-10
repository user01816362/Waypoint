# Applications

The desktop manager and in-game payload are separate applications/artifacts with different process boundaries. `desktop/` owns manager startup and native shell composition. `game-payload/` owns game-side lifecycle only and remains unimplemented until a Rust-only game adapter passes its release gate.
