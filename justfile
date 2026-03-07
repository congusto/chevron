build:
    cargo build --workspace

test:
    cargo test --workspace

clippy:
    cargo clippy --workspace

fmt:
    cargo fmt --all

run-server:
    cargo run -p chevron_server

run-client:
    cargo run -p chevron_client

run-cli:
    cargo run -p chevron_ai --bin cli_sim

simulate *ARGS:
    cargo run -p chevron_ai --bin simulate -- {{ARGS}}

# ── GitHub Pages deployment ───────────────────────────────────────────────────

# Build the WASM client and force-push dist/ to the gh-pages branch.
deploy-pages:
    cd crates/chevron_client && trunk build --release --public-url /chevron/
    git worktree add /tmp/chevron-gh-pages gh-pages 2>/dev/null || \
        git worktree add /tmp/chevron-gh-pages gh-pages
    rm -rf /tmp/chevron-gh-pages/*
    cp -r crates/chevron_client/dist/. /tmp/chevron-gh-pages/
    cd /tmp/chevron-gh-pages && git add -A && \
        git commit -m "deploy: $(git -C {{justfile_directory()}} rev-parse --short HEAD)" && \
        git push origin gh-pages --force
    git worktree remove /tmp/chevron-gh-pages

# ── Cloud Run deployment ───────────────────────────────────────────────────────

image := "australia-southeast1-docker.pkg.dev/congusto/chevron/server"

# One-time: create the Artifact Registry repo and configure Podman auth.
setup-registry:
    gcloud artifacts repositories create chevron \
        --repository-format docker \
        --location australia-southeast1 \
        --project congusto \
        --description "Chevron game server images"
    gcloud auth configure-docker australia-southeast1-docker.pkg.dev

# Build the server image locally with Podman.
docker-build:
    podman build -t {{image}}:latest .

# Push the latest image to Artifact Registry.
docker-push: docker-build
    podman push {{image}}:latest

# Run the image locally for a quick smoke test.
docker-run:
    podman run --rm -p 8080:8080 {{image}}:latest

# Deploy to Cloud Run.
#   --min-instances 0   scale to zero when idle (free tier friendly)
#   --max-instances 1   one instance = one active match at a time
#   --timeout 3600      prevent Cloud Run cutting long WebSocket connections
deploy-server: docker-push
    gcloud run deploy chevron-server \
        --image {{image}}:latest \
        --region australia-southeast1 \
        --platform managed \
        --allow-unauthenticated \
        --port 8080 \
        --timeout 3600 \
        --min-instances 0 \
        --max-instances 1 \
        --project congusto

# Build, push, and deploy in one step.
ship: deploy-server
