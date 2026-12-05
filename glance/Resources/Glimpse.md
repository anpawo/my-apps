# Glimpse | Blockchain & dApps project

Glimpse is an Epitech prototype for sharing one personal attribute with consent. An organisation can issue an attestation, the holder keeps it encrypted, and a requester can independently verify it. The holder reviews a request for one attribute and purpose, then accepts or refuses. The requester sees the shared value, so this is not a zero-knowledge proof.

## Where to look

Project folder: `~/self/epitech/blockchain`. `day-1/` is the Hardhat exercise; `glimpse/` is the app. `PLAN.md` and `GLIMPSE-NOTES.md` are historical planning notes. In the app checkout:

- `README.md`, `docs/architecture.md`, `docs/install.md`, `docs/api.md`, `docs/limits.md`, `docs/security-tests.md`: overview, demo setup, API and limits.
- `apps/web/`: Next.js, TypeScript, wagmi, viem and MetaMask. `/login` for SIWE, `/import` for PDF and claims, `/dashboard` for the vault, `/issuer` to register, issue or revoke, `/consent` to decide, `/verify` to request and verify. Routes under `src/app/api/`; network config in `src/lib/chains.ts`.
- `packages/vault/`: browser encryption, encrypted storage, consent-gated extraction and share envelopes. `EXTRACTION.md`, `PRIVACY.md`, `STORAGE.md`, `SHARING.md` describe the boundaries. `packages/shared/` defines TypeScript types, schemas and fixtures.
- `contracts/`: Solidity, Hardhat 3, viem and Ignition. `IssuerRegistry.sol` maps issuer IDs to admins and signing keys. `AttestationRegistry.sol` checks the issuer's EIP-712 signature, anchors commitments, and exposes expiry/revocation status. Exact deployment addresses: `contracts/ignition/deployments/chain-84532/deployed_addresses.json`.
- `packages/verifier/src/index.ts`: independent verifier; `attestation.ts`: shared signing and commitment encoding; `indexer.ts`: reads registry events for issuer history. The verifier checks the current anchor directly by RPC.

## Technical questions

- **What goes on chain?** Opaque IDs, issuer registry data, salted commitment, validity and revocation. The commitment is `keccak256(abi.encode(salt, attestationId, holder, attribute, valueType, valueJson))`. A random 32-byte salt prevents guessing simple values from the hash alone. The holder address, document, attribute, value and salt stay off chain.
- **What does the wallet sign?** SIWE (EIP-4361) authenticates the wallet via a nonce and does not send a transaction. EIP-712 signs structured attestations and verification requests. The attestation signature binds the chain and registry address; publishing or revoking an anchor uses an on-chain transaction and costs gas.
- **Which network?** Base Sepolia, Ethereum L2 testnet, chain ID 84532, distinct from Ethereum Sepolia. Base Sepolia test ETH pays gas; RPC reads do not need gas. The deployment has a BaseScan explorer. Use the deployment JSON and `chains.ts` for addresses and indexer settings.
- **What can be verified?** Class A is holder-declared, class B comes from a PDF with a verified PAdES signature, and class C is an organisation's signed and anchored attestation. Extraction cannot promote provenance. A valid signature proves control of an issuer key; open registry enrollment does not make an issuer trusted. FAKE test CA, no online certificate revocation checks, testnet deployment.
- **How does the vault work?** The browser encrypts each item with AES-256-GCM and wraps the item key with RSA-OAEP. The requester gets a key envelope after consent. Encrypted bytes go to storage; private keys stay in browser memory and are lost on reload. Withdrawing access cannot erase a value already decrypted by the requester.
- **What does AI do?** The local Ollama adapter extracts only consented attributes from the supplied document. Code checks output against source text and the holder reviews claims. Poppler reads PDF text and Tesseract handles scanned pages. No LLM output is itself an attestation.
- **How to demo?** In `glimpse/`, see `docs/install.md` for prerequisites and web login. `npm run demo -w contracts` exercises sign, anchor, verify and revoke on a local Hardhat chain. The web flow is issuer issue, holder import and allow, requester verify. Use synthetic fixtures for demos.
