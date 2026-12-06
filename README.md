# raydium-cp-swap

A revamped constant product AMM program optimized for straightforward pool deployment along with additional features and integrations:

- No Openbook market ID is required for pool creation
- Token22 is supported
- Built-in price oracle
- Optimized in Anchor

The program has been audited by [MadShield](https://www.madshield.xyz/). The report can be found [here](https://github.com/raydium-io/raydium-docs/tree/master/audit/MadShield%20Q1%202024).

The program assets are in-scope for Raydium’s [Immunefi bug bounty program](https://immunefi.com/bug-bounty/raydium/).

## Environment Setup

1. Install `Rust`

   ```shell
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   rustup default 1.91.0
   ```

2. Install `Solana `

   ```shell
   sh -c "$(curl -sSfL https://release.anza.xyz/v3.1.10/install)"
   ```

   then run `solana-keygen new` to create a keypair at the default location.

3. install `Anchor`

   ```shell
   # Installing using Anchor version manager (avm)
   cargo install --git https://github.com/solana-foundation/anchor avm --locked --force
   # Install anchor
   avm install 1.0.2
   avm use 1.0.2
   ```

## Quickstart

Clone the repository and test the program.

```shell
git clone https://github.com/raydium-io/raydium-cp-swap
cd raydium-cp-swap && yarn && anchor test
```

The instructions that create configs, permissions and creator fee shares are gated on the
admin key compiled into the program, so a plain `anchor test` skips those suites
(`initialize`, `initialize_v2`, `creator_fee_share` and the admin cases of
`collect_excess_lamports`). To run them, build with your local wallet compiled in as admin:

```shell
yarn test:local-admin
```

The Rust unit tests run with `cargo test -p raydium-cp-swap`.

## Building for devnet and testnet

Devnet and testnet only accept deployments, upgrades and finalizations of SBPFv3 programs
since [SIMD-0500](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0500-disable-deployment-of-sbpf-v0-v1-v2.md)
(feature `B8JJXCy5amZyWG9r7EnUYLwzXSXTxG7GZ1qZ1qggo83g`) activated there; mainnet is expected
to follow. `cargo build-sbf` and `anchor build` still default to SBPFv0, and that build fails
to deploy with `invalid account data for instruction`. Build for SBPFv3 instead:

```shell
cargo build-sbf --tools-version v1.54 --arch v3 --manifest-path programs/cp-swap/Cargo.toml --features devnet
```

Platform tools v1.52, the default of Solana v3.1.10 and the version `anchor build` pins, do
not ship the `sbpfv3` target (`can't find crate for core`), hence `--tools-version v1.54`. For
the same reason `anchor build` cannot produce this build; generate the IDL separately with
`anchor idl build` if you need it.

## License

Raydium constant product swap is licensed under the Apache License, Version 2.0.
