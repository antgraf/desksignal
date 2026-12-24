# DeskSignal

Start with the [README](README.md) for project status, build commands, and
links to the plans, helper documentation, and Windows test guides. Keep
engineering guidance in those documents and reference it here.

## Pull request workflow

1. Start each change on a fresh branch from the latest `origin/main`. Use a
   separate worktree if needed to preserve unrelated local work.
2. Implement the requested change, run relevant checks, and review the full
   diff against the base. Keep credentials and local runtime data out of Git.
3. Commit only the intended changes, push the branch, and open a PR against
   `main`. Summarize the change, verification results, and any untested areas.
4. Obtain an independent review of the PR. Monitor GitHub checks and feedback,
   address findings, push fixes, and repeat affected checks and review. Report
   blockers and distinguish missing checks from passing checks.
5. When ready, share the PR link, reviewed commit, check results, and remaining
   risks. **Stop for the user's explicit sign-off before merging.** Never enable
   auto-merge while awaiting approval. New commits require fresh sign-off.
6. After sign-off, confirm the approved commit is still current, required
   checks and reviews are satisfied, and no blockers remain. Merge the PR,
   verify the result on `main` and any post-merge checks, then report the outcome.
