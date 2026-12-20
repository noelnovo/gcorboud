# Gcorboud 0.4.1 — release tooling patch

0.4.0 production publication stopped before a verified image pair was available.
Preserve the original tag and pins. 0.4.1 changes only version metadata and safe
publication-stage diagnostics. The 0.4.0 tested dev application, content, data
contracts and rollback process below still apply. Use tag v0.4.1 and require
its matching successful two-image receipt before changing the production pin.

# Gcorboud v0.4.0 — release candidate

The publisher, delivery, renewal, renderer and regression tools use one Rust crate. Hugo content, owner workflow,
WhatsApp sender checks, private HTTPS endpoint, loopback reads and separate
`buenos-dias` PVCs stay in place. Keep `/data/posts.sqlite3` and its WAL files;
do not export, reseed or reset posts. Existing IDs, text-only hashes, UTC dates,
headlines and image blobs remain readable. Older tables gain only the same
nullable image columns. Keep the production OpenCode projection, model and
network policy from 0.3.4; dev needs no model credentials.

1. Before integration, reconcile divergent mirror histories without force or
   discarding commits. Review both trees, keeping GitLab dev's dev pins and
   current main's production pins. CI mirrors dev after GitOps writeback.
2. Merge via dev MR. Verify both image digests and revision, unchanged PVC and
   VSO mounts, Ready status, loopback health and existing list/detail/images.
   The BusyBox wget readiness command also works with the previous Alpine image.
   Use synthetic isolated tests only; do not submit a real post for verification.
3. After approval, release via MR to protected main, retaining dev and both
   histories. Tag the approved main tip `v0.4.0`, run manual protected publish,
   and pin both receipt digests via a separate production MR. Mirror main as
   well as the tag. Only then manually sync Argo to the approved pin revision.
   Repeat the read-only checks and verify certificate rotation and write route
   isolation. Stop on unexpected data, identity, model or routing changes.
4. For rollback, revert the image pair to the previous reviewed pins through
   GitOps and retain the current volume and VSO projections. Never restore a
   stale database over new posts.

# Gcorboud v0.1.0

Portfolio site with a WhatsApp-driven publishing pipeline.

Live: https://gcorboud.com
