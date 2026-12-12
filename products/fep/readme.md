# PRODUCT_CLASS: functional
# FEP — Flora Economic Protocol (headless / embeddable)
#
# Spec: documents/fep/fep.md; currency layer (LIV): documents/fep/liv.md
# Crates: flora-economy-crypto (kernel), flora-economy-contracts, flora-economy (runtime, own tables),
#         flora-economy-wasm (C-ABI wasm32 surface for client L2 replay),
#         flora-economy-witness (reference witness daemon: observe -> verify -> cosign, fork detection).
# Client SDK: packages/flora_client_core/src/economy (wallet, L0/L1 light client, FepWasmVerifier loader).
# Golden vectors: documents/test-vectors/fep/ (regen: cargo run -p flora-economy-crypto --example gen_vectors).
#   Consumer tests: Rust tests/fep_vectors.rs; TS fep_vectors.test.ts + wasm.test.ts (bit-for-bit parity).
