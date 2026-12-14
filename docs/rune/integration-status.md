# Rune integration ledger

Base: **de48e149162f165d366db4d80a88c6b44888ab43**, `preview/core-architecture`.
`git fetch origin '+refs/heads/*:refs/remotes/origin/*' --no-tags` followed by
`git merge-base --is-ancestor origin/main HEAD` succeeded on 2026-12-14.
This includes main `eb6a40796838db60928282801b1ee78ce0cf40ab` and the published
[0.8.3](https://github.com/mojomast/rizzdaw/releases/tag/v0.8.3) (`f89ea81`)
plus the verified architecture code. See the [final Linux ledger](https://github.com/mojomast/rizzdaw/blob/1c3d3800a4417e20d6ba3a049f809d3a5f22c043/docs/architecture/core-upgrade-status.md).
Its test totals describe the base only. No Windows verification of this branch.

Ownership audit: 148 remote task refs at intake, no Rune branch. T-202 owns
core and desktop integration; `task/T-202-link-proof` (5f2159f) is proof
work only. T-164 (5cc775c) stays separate. T-203/T-204 (e639d1b/a144320)
own website and production captures. Windows owns release and packaging.
All Rune work is confined to `experimental/rune` and `docs/rune`.

| Branch | Assignment | State |
|---|---|---|
| task/R-01 | Platform, pin and Linux smoke | dispatched |
| task/R-02 | Tokens and components | dispatched |
| task/R-03 | Parameter gestures | dispatched |
| task/R-04 | Timeline and peaks | dispatched |
| task/R-05 | Framework-neutral controller | dispatched |
| task/R-06 | Visual verification | dispatched |
| preview/rune | R-07 studio integration and three directions | lead |
| R-08 / R-09 | Mixer and devices | pending model bindings |
| R-10 / R-11 | Editor feasibility and isolated agent fixtures | queued |

R0 requires a locked build, native startup, headless output and production
isolation. Each milestone records unresolved findings separately from passes.
