## DraimHorizon 1.0.1 preparation

Native package preflight now checks support-module destinations against the pinned SDK's actual gameplay files. It recognizes the split Sunrise gameplay crates and rejects obsolete destinations before invoking the native compiler.

Missing-hook diagnostics show same-name SDK candidates and explain explicit SDK refusals. A candidate is not an automatic replacement: its signature and behavior still require verification.

This is preparation work, not an installable public release. The Sunrise adapter still has unsupported native targets and obsolete module destinations. The Horizon Nightly pin also needs refreshing before release. See `platforms/sunrise/dev-migration.md` for the current blockers.
