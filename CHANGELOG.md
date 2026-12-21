# Changelog

## Unreleased

### Added

- Implement EFI variable inspector: efivars binary parser (attrs+GUID+name+payload), UTF-16 decode, BootOrder/boot entries, SecureBoot state; sigmaos-efivars CLI (2026-12-08, `5585ca3`)
- Add nvram subcommands reading real efivarfs via efivar crate (2026-12-06, `f4c8308`)
- Add persistent store and CLI over the component model (2026-12-06, `4fc7f70`)

### Changed

- Update wiki: Standardize format with AAA pattern, principles, architecture (2026-11-22, `0a1b8f3`)
