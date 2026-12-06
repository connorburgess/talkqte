# Licensing TalkQTE

TalkQTE uses the [Sustainable Use License, Version 1.0](LICENSE), with separate commercial agreements for uses outside that license. Connor Burgess is the copyright holder, licensor and project steward. Seatbelt Labs is the studio name he publishes under; it is not a company and is not a party to the license. This guide explains the policy; it does not add restrictions to or replace the license text.

The source is public, but the commercial-use restrictions mean this is **source-available**, not OSI-approved open source. The same rules apply to everyone, including companies that make other meeting tools. There is no list of prohibited competitors.

## Everyday use and commercial products

| Use                                                                                   | Under the Sustainable Use License                                                                  |
| ------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Use the app personally                                                                | Permitted without a license fee                                                                    |
| Use it for your company's internal meetings and work                                  | Permitted without a license fee                                                                    |
| Use your own installation while consulting or doing paid client work                  | Permitted as your internal business use; this does not include selling customers access to TalkQTE |
| Inspect or modify it for a permitted use                                              | Permitted                                                                                          |
| Share a fork or copy free of charge for noncommercial purposes                        | Permitted with the license, notices, and a prominent notice of modifications                       |
| Sell or commercially redistribute TalkQTE or a modified version                       | Requires a separate commercial agreement                                                           |
| White-label TalkQTE for customers or embed its implementation in a commercial product | Requires a separate commercial agreement                                                           |
| Sell access to TalkQTE as a hosted service                                            | Requires a separate commercial agreement                                                           |

An integration that connects a permitted TalkQTE installation to another application's API, without incorporating or distributing TalkQTE's implementation, does not by itself require a commercial agreement. The other application's terms still apply. Using your own notes, questions, or exported meeting content in paid work is not redistribution of TalkQTE's software.

The distinction is how the software is used or distributed, not whether its user earns money. Charging for a client-facing product powered by TalkQTE is different from using the app yourself during a paid meeting. If a case does not clearly fit the license, request terms before shipping it.

For a platform that uses TalkQTE as one part of something larger, including a hosted or managed service where no copy is handed over, a working test is whether TalkQTE is the thing being sold or a tool supporting something else being sold. A product, service, or module whose commercial value comes entirely or substantially from TalkQTE's functionality is outside "your own internal business purposes" and needs a commercial agreement, whether or not customers ever see TalkQTE. This follows [n8n's published explanation](https://github.com/n8n-io/n8n-docs/blob/53637d1c42bb95f19c4656637170e4158ba036e2/docs/n8n-community-license/license-faq.md) of the same license text for its own software; it is guidance, not a ruling on any particular case.

For commercial terms, open a [licensing inquiry](https://github.com/connorburgess/talkqte/issues/new?title=Commercial%20licensing%20inquiry) requesting a private contact. Keep confidential business details out of public issues. A commercial agreement is separate from buying the project; an inquiry does not grant permission.

## Open boundary pledge

TalkQTE intends to stay source-available under the [Sustainable Use License, Version 1.0](LICENSE) with a clear boundary between the local desktop runtime and any future paid service:

- **Kept in this repository:** The local desktop runtime—audio capture, OS keychain storage and bring-your-own-key provider adapters, local meeting storage and Markdown export, and the cue loop—will stay source-available and un-obfuscated in this repository under the Sustainable Use License, Version 1.0.
- **Outside the local runtime (planned, not yet available):** Any future paid **Pro** or **Team** offerings have not been built or launched yet and would live outside the local runtime—for example, managed provider keys and billing, signed and notarized auto-updating builds, and optional hosted sync or team services.

This pledge states TalkQTE's product boundary in this policy guide; it does not modify or replace the [Sustainable Use License, Version 1.0](LICENSE) text or add restrictions.

## Name and logo

The software license does not grant trademark rights in the TalkQTE name or logo. A modified version shared with others needs its own name and icon unless you have permission to use TalkQTE's. See the [name and logo guide](TRADEMARKS.md) for what is fine without asking and what needs permission.

## Future versions

The licensor may offer future versions of TalkQTE under different terms, and may offer separate terms to a particular person or company. A version that has already been published keeps the terms it was published under for anyone who received it.

## Third-party material

Third-party dependencies, assets, and license documents retain their own terms; the project license does not relicense them.

## Bundled fonts

The app bundles two open-licensed font families in `public/fonts/`, each distributed under the SIL Open Font License, Version 1.1:

- **Manrope Variable** — [LICENSES/MANROPE-OFL.txt](LICENSES/MANROPE-OFL.txt)
- **IBM Plex Mono** — [LICENSES/IBM-PLEX-MONO-OFL.txt](LICENSES/IBM-PLEX-MONO-OFL.txt)

Both notices are also included in `src-tauri/THIRD-PARTY-NOTICES.txt`, which ships inside the desktop app bundle.

## Contributions

New contributions follow [CONTRIBUTING.md](CONTRIBUTING.md) and the [contributor agreement](CONTRIBUTOR_LICENSE_AGREEMENT.md). Contributors retain copyright and give the steward permission to license their contributions under other terms, including commercial terms. The agreement applies only when accepted; it is not retroactive and does not convert earlier DCO sign-offs into consent.

The original [DCO 1.1](LICENSES/DCO-1.1.txt) is preserved unchanged for historical reference. Current commit sign-offs record contribution origin; they do not certify DCO 1.1 or replace explicit contributor-agreement acceptance.

## Sources of the standard terms

- The Sustainable Use License body is reproduced unchanged from [n8n's license](https://github.com/n8n-io/n8n/blob/01bd57cddf11e8173b16adce1b22a8eb94598672/LICENSE.md#sustainable-use-license). n8n-specific enterprise and branch exclusions are not part of TalkQTE's policy.
- The short contributor agreement follows the [Indie Open Source Tiny CLA](https://github.com/indieopensource/tiny-cla/blob/v1.0.0/cla.md), also used by [n8n](https://github.com/n8n-io/n8n/blob/01bd57cddf11e8173b16adce1b22a8eb94598672/CONTRIBUTOR_LICENSE_AGREEMENT.md), with Connor Burgess named as steward.
