# Test fixtures

- `v0.6.6.compose` … `v0.6.8.compose` and their `.sigstore.json` bundles: the `docker-compose.yml`
  and `docker-compose.yml.sigstore.json` attached to those Sovrel releases, byte for byte (Git
  doesn't convert their line endings; see `.gitattributes`). All three were made with the Release
  button, so they are signed as `release.yml@refs/heads/main`.
- `other-signer.txt` and `other-signer.sigstore.json`: a real cosign v3 blob signature by someone
  else (an email identity through GitHub's OAuth issuer), copied from
  [sigstore-rust](https://github.com/sigstore/sigstore-rust) (`sigstore-verify` 0.18.0,
  `test_data/bundles/cosign-v3-blob.*`), Apache-2.0.
