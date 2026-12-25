Thank you for your interest in contributing to this project!

## Opening Issues

Issues for bug reports, feature requests and others are all welcome!

## Pull Requests

Pull requests of any kind are welcome too. However, please note that we might not always be able to accept feature contributions as-is. Added feature should match nitrogql's goals.

See below for how to set up development environment.

### Documentation

New features may require corresponding documentation updates. Documentation updates accompanying feature contribution is very appreciated, but it is not necessary. A maintainer can supplement the needed documentation.

## Development Environment

Below are instructions for setting up your development environment.

### Prerequisites

This project is written in Rust. You will need to install Rust and Cargo to build this project. You can find instructions for installing Rust [here](https://www.rust-lang.org/tools/install).

Also, this project maintains Node.js integrations. You will need to install Node.js and npm to build the Node.js integrations. You can find instructions for installing Node.js [here](https://nodejs.org/en/download/).

### Build and Test

Usual commands like `cargo build`, `cargo test` or `cargo watch` (you need [cargo-watch](https://crates.io/crates/cargo-watch) for this) should work.

#### Snapshot testing

When you want to update snapshot tests, [cargo-insta](https://crates.io/crates/cargo-insta) is required. Instead of `cargo test`, run `cargo insta test` for snapshot-testing-aware results. When snapshots are to be added or updated, run `cargo insta review` to review and apply the changes.

#### Coverage

To generate coverage file, run `make coverage`. This will generate a `coverage/lcov.info` file which can be loaded by the [Coverage Gutters](https://marketplace.visualstudio.com/items?itemName=ryanluker.vscode-coverage-gutters) extension.

Note that this requires below dependencies to be installed:

- `rustup component add llvm-tools-preview`
- `cargo install grcov`

### Building the Node.js integration

We have a small set of scripts for building the Node.js integration.

1. `./build/build-rust.sh` to build Rust code into the addon of the CLI and the WASM file of the loaders.
2. `./build/build-node.sh` to copy them into the Node.js packages.

For a production build, you need to have `wasm-opt` and `wasm-snip` installed.

### Native addon of the CLI

`@nitrogql/cli` loads a Node.js addon (`crates/napi`) in the package for the current platform (e.g. `@nitrogql/cli-linux-x64`). These packages are not in the repository. `./build/build-node.sh` puts the package for your platform into `node_modules`, and `publish.yaml` adds the published ones to `optionalDependencies` of `@nitrogql/cli`. `npm install` may remove the package from `node_modules`; run `./build/build-node.sh` again in that case.

#### Adding a package for a new platform

`publish.yaml` publishes with [trusted publishing](https://docs.npmjs.com/trusted-publishers), which can only be configured for packages that already exist on npm. So before the first release that includes a new `@nitrogql/cli-*` package, publish a placeholder and configure it:

```sh
package=@nitrogql/cli-linux-x64
dir=$(mktemp -d)
echo "{ \"name\": \"$package\", \"version\": \"0.0.0\" }" > "$dir/package.json"
npm publish "$dir" --access public
npm trust github "$package" --file publish.yaml --repo uhyo/nitrogql --allow-publish
```

Otherwise `publish.yaml` fails at that package, before it publishes `@nitrogql/cli`. The names of all packages are in `NATIVE_PACKAGES` in `publish.yaml`.
