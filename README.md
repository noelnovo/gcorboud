# Gisèle Corboud — Hugo site

Lightweight migration of the `gcorboud.com` portal to Hugo. Reorganizes the old site into artwork galleries, biography, literature, criticism, and a blog-style archive of events and comments.

## Development and build

The artwork archive uses Hugo (tested with Hugo extended 0.169). The dynamic
"Buenos días" section adds a persistent Rust service and SQLite. It can request
a headline without a human session and does not rewrite the submitted text.

```sh
hugo server
hugo --minify
```

The compiled site is generated in `public/` and can be hosted as static files. Original `.html` URLs are preserved via aliases.

## Development deployment (GitOps)

- Internal URL: <https://gcorboud.int.downops.win/>.
- Every push to `dev` on GitLab runs Hugo validation, builds a
  `dev-<VERSION>-<commit>` image, and publishes it to Harbor (`gcorboud/gcorboud`).
- CI pins digests in `k8s/dev/kustomization.yaml`, notifies the ArgoCD webhook, and
  mirrors the full branch to GitHub. There is no registry polling script.
- ArgoCD applies `k8s/dev` from `dev` in the `gcorboud-dev` namespace; Kubernetes
  replaces the pod when the image reference changes and checks `/healthz`.
- CI credentials, image pulls, and GitOps access come from Vault. Publishing uses
  GitLab OIDC; GitOps access and dev pulls keep their existing AppRoles. New
  readers use projected JWTs. AppRole SecretIDs are created outside Git. Do not
  add secrets to the repo.
- Production: <https://gcorboud.com/>. Prepared via a release MR `dev` → `main`,
  a protected `v<VERSION>` tag, and manual CI publish. CI delivers
  `production-receipt.json` with tested digests; a separate MR pins those images
  in `k8s/prod/kustomization.yaml`. Argo `gcorboud-prod` syncs manually to the
  approved commit. A push to dev never publishes to prod.
- New CI uses GitLab Client JWT/OIDC to read only this site's Harbor and mirror
  credentials from Vault. Periodic tokens and their previous renewals are retained;
  they are not the new publishing mechanism.

## Buenos días: publishing from WhatsApp

From the already authorized sender, send any text message; it is published
verbatim, with paragraphs and line breaks:

```text
Title or first sentence

The full text.
```

The existing webhook verifies Meta's signature, the business number, and the
sender before enqueuing. Only `health` is reserved for its WalletTracker check;
blank messages are ignored. No WhatsApp replies are sent. The text is published
verbatim, without executable Markdown/HTML or rewriting. The publisher stores a
separate headline of up to 80 characters without truncating the body. Service
limit: 65,536 characters; WhatsApp may impose a smaller one. The list shows
20 entries per page, **only date and title**, linked to the full article.

The writer listens on TLS only, on the private ClusterIP service
`gcorboud-publisher.gcorboud-prod.svc.cluster.local:8443`, route
`POST /v1/buenos-dias/posts`. Nginx and Cloudflare do NOT route this API. The
network only
admits the WhatsApp pod and still requires a JWT from the
`gcorboud-whatsapp-publisher-prod` service account. RS256, issuer, audience
`gcorboud-posts-api`, expiry, client, subject, and exact permission are verified.
Dev has a different identity, database, and certificate; it does not publish to prod.

The webhook obtains 5-minute access tokens via Client Credentials, keeps them
only in memory, and replaces them automatically. The persistent client secret
is in `gcorboud/gcorboud/publisher/prod`; VSO projects it only to the webhook.
The backend does NOT receive that secret. The CA is in
`gcorboud/gcorboud/publisher/ca`; the signing key stays internal in Vault PKI
`gcorboud-pki`. VSO renews the 7-day certificates automatically and the
backend reloads them without restarting. Never disable TLS verification.

Cluster DNS intermittently returned `10.2.0.10` for the public Keycloak issuer,
causing connection errors. Only Gcorboud and WhatsApp pods pin its two verified
public IPv4 addresses via `hostAliases` in the versioned declarations. HTTPS
name, SNI, issuer, and certificate validation are preserved; CoreDNS/AdGuard
were not changed and insecure TLS is not used. Review those addresses if
Keycloak's public publication changes.

Message IDs are hashed and act as idempotency keys: the same message does not
create duplicate entries even on retry. Reusing an ID with different text
returns 409. Additional publish limit: 30 entries/hour. The webhook retries
failures for up to 24 hours, then marks the job failed. The temporary queue
body is deleted on completion or retry exhaustion; it is not logged. Posts are
kept in the `buenos-dias` PVC (dev/prod separate). There is no public
delete/edit or scheduled application backups: only Vault has Kubernetes backups.
Losing the disk/node may lose articles.

### Publisher, delivery and site checks

Run these from the repository root. The Hugo output must be minified, as it is in CI.

```sh
hugo --minify --destination public
cargo test --manifest-path rust/Cargo.toml --locked --all-targets
PUBLIC_DIR="$PWD/public" cargo test --manifest-path rust/Cargo.toml --locked --test site -- --ignored --skip capture_snapshot
cargo run --manifest-path rust/Cargo.toml --locked --bin render -- --check
```

Tests use synthetic keys and data, including forged signature, expired token,
wrong audience/identity/permission, XSS, long content, persistence,
idempotency, and limits. Automated tests do not request production credentials.

CI explicitly runs the three full-checkout checks in the second test command.
They cover the archive, site navigation, delivery safeguards and built HTML.
The separate `capture_snapshot` tool is for owner-approved review only: set
`PUBLIC_DIR` and `SNAPSHOT_OUTPUT` to absolute paths and run `cargo test
--manifest-path rust/Cargo.toml --locked --test site -- --ignored capture_snapshot`.
It creates a new file; never replace the reviewed fixture as part of a normal build.

The `render` binary uses the resource templates in `rust/src/bin/render`
and the non-secret site settings in `ci/site.json`. Use `--write` instead of
`--check` for an intentional manifest update. Review all seven outputs; existing
image pins remain owned by the delivery and release workflows.

The `delivery` binary is built separately from the runtime image. The protected
schedule runs `renew` only. Protected dev pushes and approved version-tag jobs
run `publish` with the scoped OIDC identity; production creates a receipt,
never an automatic Argo sync. Do not run either command as a local test.

### Secrets in Vault

The dedicated KV-v2 engine is `gcorboud/`, with separate folders for this site
and Siarmonia. This repo uses `gcorboud/gcorboud/harbor-ci`,
`gcorboud/gcorboud/harbor-pull`, `gcorboud/gcorboud/github`, and
`gcorboud/gcorboud/gitops`. Each consumer keeps a read policy limited to its
paths. CI access tokens and AppRole SecretIDs remain bootstrap credentials
outside Git; they are not included in images.

## Structure

```text
content/       pages, galleries, criticism, and posts in Markdown
layouts/       Hugo templates
assets/css/    responsive styles
static/images/ original portfolio images
hugo.toml      menus and configuration
```

Texts and images come from the original site and belong to their respective
authors. They have been reordanized for the new structure; some typos from the
legacy site may remain.

## Architecture (DevOps overview)

Gcorboud is a static Hugo site served from Kubernetes, with a small Rust
"Buenos días" service that accepts posts from an authorized WhatsApp sender and
renders them dynamically. The publisher requests headlines through OpenCode
without starting an agent or creating a chat session.

### Buenos días publishing flow

```mermaid
flowchart LR
    WA[WhatsApp] -->|webhook| Bot[WhatsApp Bot]
    Bot -->|HTTPS + JWT| Pub[Publisher]
    Pub -->|generate title| OC[OpenCode text generation]
    Pub -->|store| DB[(SQLite PVC)]
    Visitor[Visitor] -->|HTTPS| CF[Cloudflare]
    CF --> Nginx Nginx + Hugo]
    Nginx -->|proxy /buenos-dias/| Pub
    Pub -->|read| DB
```

### Delivery (GitOps)

```mermaid
flowchart LR
    Dev[Push to dev] --> CI[GitLab CI]
    CI -->|build + test| Harbor[Harbor registry]
    Harbor -->|digest pin| GitOps[k8s manifests]
    GitOps --> Argo[ArgoCD]
    Argo --> K8s[Kubernetes]
    K8s -->|healthz| OK[Ready]
```

### Key points
- **Static + dynamic**: Hugo builds the site; the publisher serves only the
  "Buenos días" section from SQLite.
- **Private by design**: the write API (`:8443`) is not publicly exposed; only
  the bot reaches it over internal network with JWT.
- **Embedded images**: stored in SQLite and served as base64 (avoids routes
  blocked by the edge).
- **AI titles**: the publisher requests a concise Spanish headline and falls back
  to an excerpt if generation is unavailable.
- **CI/CD\**: imutable images in Harbor, digest pinning, manual ArgoCD sync
  to production.
- **Secrets\**: Vault (KV-v2) with least-privilege policies;VSO projects
  credentials; nothing in Git.
- **Multi-sender**: configurable allowlist (owner + grandmother).

## Scope and limits

- The 32 accessible HTML pages found by the crawl were migrated, reorganized
  as pages, galleries, criticism, and publications.
- Downloaded images and old routes were preserved via redirects.
- Broken osCommerce example links, registration, purchase, and `file:///C:/...`
  resources from the original are not reproduced.
- The reader space is a comment archive, not an active form. Prices, contacts,
  and statements in the archive are historical and not verified as current
  information.
- Annual entries from 2007–2010 are grouped by year; the December 31 used in
  their metadata is a sorting date, not the date of every event.
- The design was rebuilt with a dark background, violet accents, and a
  responsive layout; it is not a pixel-perfect replica of the old tables.

## Headline generation

Production sets `OPENCODE_TITLE_MODEL` to `github-copilot/gpt-6.2-sol` in the publisher
Deployment. Verify replacement models with a synthetic title request from the
publisher before deploying. An empty value deliberately disables generation;
when disabled or when a request fails, the publisher uses a concise excerpt
from the post. Neither path creates chat history or rewrites the article. The
WhatsApp receiver only delivers the post; it does not generate headlines.
