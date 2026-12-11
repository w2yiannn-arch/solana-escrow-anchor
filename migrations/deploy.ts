// Deploy hook invoked by `anchor deploy` with the provider configured in
// Anchor.toml. The escrow program needs no post-deploy initialization:
// offers are created permissionlessly through the `make` instruction.

import * as anchor from "@anchor-lang/core";

module.exports = async function (provider: anchor.AnchorProvider) {
  anchor.setProvider(provider);
};
