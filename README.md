# Portfolio MCP

Rust MCP server for [Gaurav Saini's portfolio](https://gaurav.dev). It uses the [portfolio REST API](https://gaurav.dev/swaggerui/index.html) as its data source and the official Rust MCP SDK's Tower service for Streamable HTTP.

## Run

Requires Rust 1.100 or later. Set `MCP_SERVER_PORT` to the port where the Streamable HTTP server should listen, then run the following command.

```sh
cargo run --locked
```

Use `http://127.0.0.1:<port>` as the Streamable HTTP URL in your MCP client. For a stdio client, use the following command from this repository.

```sh
cargo run --quiet --locked -- --stdio
```

The default allowed HTTP hosts are `localhost`, `127.0.0.1` and `::1`. Use `MCP_ALLOWED_HOSTS` for a comma-separated override, and `MCP_ALLOWED_ORIGINS` to allow specific browser origins.

Set `PORTFOLIO_URL` to change the upstream portfolio service root. The server appends `/api` to this URL. The default is `https://gaurav.dev`.

Set `AXIOM_LOG_INGEST_TOKEN`, `AXIOM_LOG_INGEST_LOGSPACE`, and optionally `AXIOM_LOG_INGEST_URL` to send structured HTTP request logs to Axiom. The events use `source: "axum"`, scope and service name `portfolio-mcp`.

`AXIOM_LOG_INGEST_URL` accepts an Axiom edge base URL or a full ingest URL. The `/v1/logs` and `/v1/ingest/<dataset>/logs` endpoints receive OpenTelemetry logs over HTTP as JSON.

## ARM64 Docker image

Build an ARM64 image locally:

```sh
docker buildx build --platform linux/arm64 -t portfolio-mcp:arm64 --load .
```

Supply `MCP_SERVER_PORT` when running the container over HTTP. The server binds to `0.0.0.0` at that port. Set `PORTFOLIO_URL` for the upstream portfolio service.

## GitHub Actions deployment

Pull requests to `main` run the tests and build the Linux ARM64 image. Pushes to `main` publish `ghcr.io/<owner>/portfolio-mcp:main-arm64` and deploy that tag over SSH. The workflow uses the host's existing `portfolio_mcp.service` user unit and replaces the `portfolio_mcp` Podman container it manages. The published port binds to `127.0.0.1` on the deployment host for a local reverse proxy.

Add these repository secrets under **Settings → Secrets and variables → Actions**.

| Secret | Value |
| --- | --- |
| `SSH_HOST` | ARM64 deployment host |
| `SSH_USERNAME` | Account that owns the Podman container and user service |
| `SSH_PRIVATE_KEY` | Private key for that account |
| `SSH_PASSPHRASE` | Passphrase if the private key is encrypted |
| `CONTAINER_AXIOM_LOG_INGEST_TOKEN` | Ingest token if Axiom logging is enabled |
| `GH_PACKAGE_PAT` | GitHub classic PAT with `write:packages` and access to the GHCR package |

The workflow uses `GH_PACKAGE_PAT` to publish and pull the image. Set the `GH_PACKAGE_USERNAME` repository secret if the PAT belongs to an account other than the repository owner.

Set the following deployment settings as repository secrets.

| Secret | Default or purpose |
| --- | --- |
| `CONTAINER_EXTERNAL_PORT` | Required host port |
| `CONTAINER_INTERNAL_PORT` | Required container listening port |
| `CONTAINER_MCP_ALLOWED_HOSTS` | Comma-separated hostnames. Include the public MCP hostname if the proxy forwards it. |
| `CONTAINER_MCP_ENABLE_CONTACT` | Defaults to `true`. Set to `false` for read-only deployment. |
| `CONTAINER_PORTFOLIO_URL` | Defaults to `https://gaurav.dev` |
| `CONTAINER_AXIOM_LOG_INGEST_LOGSPACE` | Axiom dataset, required when enabling Axiom logging |
| `CONTAINER_AXIOM_LOG_INGEST_URL` | Optional Axiom ingest endpoint |

The GitHub Actions deployment accepts MCP clients that omit the `Origin` header from any network that can reach the public endpoint. Browser clients that send `Origin` need a deployment configured with their exact origins.

## Resources

Resources return live JSON from the corresponding public REST endpoint. The authenticated administration routes are outside the server's scope.

The server tells MCP clients to use resources for all portfolio questions. For “What does Gaurav do?”, read `gaurav://portfolio/profile` first and use `gaurav://portfolio/experiences` for more detail. The client must support reading resources and supplying them to the model. If it offers a resource picker, attach the relevant resources there.

| MCP URI | REST endpoint |
| --- | --- |
| `gaurav://portfolio/profile` | `GET /api/profile` |
| `gaurav://portfolio/experiences` | `GET /api/experiences` |
| `gaurav://portfolio/socials` | `GET /api/socials` |
| `gaurav://portfolio/technologies` | `GET /api/technologies` |
| `gaurav://portfolio/repos` | `GET /api/repos` |
| `gaurav://portfolio/blogs` | `GET /api/blogs` |
| `gaurav://portfolio/wordpress` | `GET /api/wordpress` |
| `gaurav://portfolio/wordpress/{id}` | `GET /api/wordpress/{id}` |

The WordPress post template takes a positive integer ID, such as `gaurav://portfolio/wordpress/1`.

## Prompts

Choose a starter question from your MCP client's prompt picker or slash-command menu, if available. The prompts take no arguments and include live portfolio resources when selected.

| Prompt | Included resources |
| --- | --- |
| `gaurav_overview` | Profile |
| `gaurav_work_history` | Work experience |
| `gaurav_projects` | Repositories and technologies |
| `gaurav_technology_stack` | Technologies and work experience |
| `gaurav_writing` | Portfolio and WordPress blogs |
| `gaurav_public_links` | Public profiles and links |
| `gaurav_contact_options` | Public contact channels |
| `gaurav_draft_message` | Profile |

## Contact Gaurav

The server enables `contact_gaurav` by default. Set `MCP_ENABLE_CONTACT=false` when starting the server to serve only resources and prompts. Use an authenticated reverse proxy when exposing an email-enabled HTTP instance externally.

Invoke the tool only when the user explicitly requests delivery and supplies their full name as `username`, a valid reply `email` and a plain-text `message`. The server shows those details in an MCP form elicitation prompt and sends the email only after the client returns an accepted form with approval selected. The client must support interactive form elicitation on an MCP version through `2025-11-25`. HTTP uses sessions when contact is enabled.

Run `cargo test --locked` to check resource reads and the email approval flow against a local upstream.
