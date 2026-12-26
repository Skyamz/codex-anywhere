set -eu
cd ~/codex-build.qsAeYNpG
export CARGO_HOME="$PWD/cargo" RUSTUP_HOME="$PWD/rustup" PATH="$PWD/cargo/bin:$PATH"
curl --fail --retry 2 -sS https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init -o rustup-init
curl --fail --retry 2 -sS https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init.sha256 -o rustup.sha
sha256sum -c rustup.sha
chmod +x rustup-init
./rustup-init -y --no-modify-path --profile minimal --default-toolchain stable
cargo build --locked --release --quiet
cargo test --locked --release --quiet
python3 -m unittest test_controls
file target/release/codex-anywhere-assistant-linux
sha256sum target/release/codex-anywhere-assistant-linux