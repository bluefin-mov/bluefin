# Public Connect directory release asset

connect-directory.json is embedded automatically into every shared core. Only
public endpoint identity, public certificate pin, the Connect service name, and
approved relay URLs belong here. Direct IP addresses, account data, credentials,
and personal infrastructure names do not.

Update the file only from the canonical output of the maintained
provision-connect-directory helper after an authenticated deployment export.
Commit the public descriptor and retain its deployment source and exact hash in
the release receipt. See docs/bluefin/connect-directory-release.md.

An empty file is a development placeholder and does not qualify a release.
Shipping qualification must parse the actual nonempty committed asset with the
helper and verify that fresh installations use its pin without local settings.
