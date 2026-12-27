# Bluefin web operations and rights review

Reviewed December 26, 2026 for bluefin.mov. These are release and response procedures for maintainers. The public documents are [privacy](../../apps/bluefin-gpui/site/legal/privacy.html), [terms](../../apps/bluefin-gpui/site/legal/terms.html) and [copyright and contact](../../apps/bluefin-gpui/site/legal/copyright.html). Keep them accessible before sign-in and without JavaScript. Changes to provider contracts, operator, distribution or data flows require review. This document gives no legal clearance.

## Receiving and reviewing reports

At this prelaunch stage, monitor [project issues](https://github.com/bluefin-mov/bluefin/issues) for redacted requests. Keep the public contact instructions accurate. GitHub issues are public. Never ask anyone to post a legal notice, credentials, signatures, addresses, account information or private links there. If a report contains personal data, restrict public exposure using repository moderation and GitHub support. Keep any required evidence in restricted storage. An issue is only a way to initiate contact. If sensitive follow-up is necessary before a private channel exists, escalate to the operator privately and arrange a secure channel first.

### Planned Pilfrr Mail routing

These addresses are reserved in the project plan. No mailbox, MX change, forwarder or mail retention service is required during prelaunch. Do not advertise them as working before a delivery and reply check.

| Proposed recipient | Handling |
| --- | --- |
| admin@bluefin.mov | Site operator and routing problems |
| privacy@bluefin.mov | Personal data, parents and corrections |
| dmca@bluefin.mov | Copyright notices and counter-notices |
| copyright@bluefin.mov, takedown@bluefin.mov | Same restricted queue as DMCA |
| legal@bluefin.mov | Other legal inquiries |
| report@bluefin.mov, abuse@bluefin.mov | Abuse and problematic listings |
| security@bluefin.mov | Confidential security reports |

When Pilfrr is ready, create named aliases with least-privilege membership. Keep catch-all delivery off. Publish Pilfrr's actual DNS records after checking the domain for conflicts. Verify inbound routing, authenticated replies, bounce handling and spam quarantine with synthetic messages from a different domain. Confirm that a reply never reveals a private destination. Define retention and backup deletion with the operator. Then replace the temporary public intake instructions, update the privacy date and link the new channels. Recheck published pages and the packaged player.

### Response procedure

1. Assign an owner, track receipt time and a private case number, and record the affected URL, edition, build or provider. Acknowledge receipt without repeating identifying details. Avoid requesting an entire work.
2. Distinguish Bluefin-hosted files, proxy responses, links, private libraries and external providers. Review Bluefin's own listing even if someone else hosts the media. For privacy requests verify identity proportionately, check the relevant stores and processors, and respond under applicable deadlines. Explain browser-only deletion and any records outside the operator's control.
3. Check grant, jurisdiction, expiry, attribution, permitted uses and exceptions. For copyright notices check the elements in [17 USC 512(c)(3)](https://www.law.cornell.edu/uscode/text/17/512). Promptly escalate incomplete, disputed or urgent matters. Disable affected delivery expeditiously where appropriate. Address direct routes, caches, downloadable bundles and older versions. Preserve a dated decision and inform affected parties privately.
4. Where the statutory process applies, refer counter-notices to the designated agent and counsel. Check signature, removal identification, required statements, consent to jurisdiction and service. Follow the notice and litigation provisions of section 512(g), including the applicable 10–14 business day restoration window. Avoid automatic reinstatement without checking for a court action. Record review and disposition, minimize retained data and honor legal holds.
5. Evaluate repeat abuse and restrict access where appropriate. Before relying on a section 512 safe harbor, determine which activities qualify, adopt and reasonably implement the applicable repeat-infringer policy, consider standard technical measures and meet applicable designation, publication and renewal requirements. An email alias does not register a [Copyright Office agent](https://www.copyright.gov/dmca-directory/). No registration or statutory protection is claimed here.

## Release decisions

* Keep Remote user-initiated and separate from provider playback. Preserve capture blocks and account restrictions. Do not add stream extraction, DRM workarounds, provider credential automation or unauthorized relays. Reassess both provider and developer contracts before enabling a branded integration. See the [US Copyright Office on section 1201](https://www.copyright.gov/title17/92chap12.html).
* For material we serve directly, record the edition, grant, attribution and territories. The Worker checks Cloudflare's country for every allowed book, including portable requests. Unknown country fails closed. Browser country selection is a preference. IP location can be inaccurate. No country restriction applies to downloading the application. Check the [Gutenberg distribution conditions](https://www.gutenberg.org/policy/license.html) before changing editions.
* Keep Web Analytics disabled for bluefin.mov. Check effective zone settings, page traffic, CSP, referrer policy and loaded origins on each deployment. Hosting metadata still exists. Never send stable identity plus viewing choices to advertising or analytics. Revisit [video privacy](https://www.law.cornell.edu/uscode/text/18/2710), [children's privacy](https://www.ftc.gov/business-guidance/resources/complying-coppa-frequently-asked-questions), [Utah applicability](https://attorneygeneral.utah.gov/wp-content/uploads/2023/12/UCPA-FACT-SHEET-FOR-BUSINESSES.pdf) and other applicable states if audience, telemetry or business model changes. Review child-directed features before enabling collection.
* Check the actual package with the [web release procedure](../../apps/bluefin-gpui/site/README.md), the [public-source scan](../../gates/public-source/README.md) and [native evidence](bluefin-clients/UNRESOLVED.md) for applicable native builds. Preserve earlier corresponding source while offering a binary. Test the published link and a clean rebuild. Verify exact source and notices, including Rust standard library, third-party fonts, JS vendors, artwork, modifications, assets and media attribution. Package metadata alone cannot resolve these obligations. Before distributing a cryptography change internationally, document its classification, publication and any notification obligations under [EAR 734](https://www.bis.gov/regulations/ear/734) and [15 CFR 742.15](https://www.law.cornell.edu/cfr/text/15/742.15).
