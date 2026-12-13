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

## Portfolio tools and resources

Read-only tools and MCP resources return live JSON from the public GET endpoints in the [Swagger spec](https://gaurav.dev/swaggerui/doc.json). The profile includes public contact details, and the socials endpoint lists public profiles and handles. The authenticated administration routes are outside the server's scope.

ChatGPT discovers the portfolio tools through `tools/list`. After deploying an update, refresh the connection from the plugin's detail page in ChatGPT, then select it in a chat and ask “What does Gaurav do?” The server also supports `resources/list` and `resources/read` for clients with native resource access.

| MCP tool | MCP resource URI | REST endpoint |
| --- | --- | --- |
| `get_gaurav_profile` | `gaurav://portfolio/profile` | `GET /api/profile` |
| `get_gaurav_experience` | `gaurav://portfolio/experiences` | `GET /api/experiences` |
| `get_gaurav_socials` | `gaurav://portfolio/socials` | `GET /api/socials` |
| `get_gaurav_technologies` | `gaurav://portfolio/technologies` | `GET /api/technologies` |
| `get_gaurav_projects` | `gaurav://portfolio/repos` | `GET /api/repos` |
| `get_gaurav_blogs` | `gaurav://portfolio/blogs` | `GET /api/blogs` |
| `get_gaurav_wordpress_posts` | `gaurav://portfolio/wordpress` | `GET /api/wordpress` |
| `get_gaurav_wordpress_post` | `gaurav://portfolio/wordpress/{id}` | `GET /api/wordpress/{id}` |

The WordPress post tool takes a positive integer `id`. The corresponding resource URI for ID `1` is `gaurav://portfolio/wordpress/1`.

## Prompts

Choose a starter question from your MCP client's prompt picker or slash-command menu, if available. The prompts take no arguments and include live portfolio resources when selected.

| Prompt | Included resources |
| --- | --- |
| `gaurav_overview` | Profile |
| `gaurav_work_history` | Work experience |
| `gaurav_projects` | Repositories and technologies |
| `gaurav_technology_stack` | Technologies and work experience |
| `gaurav_writing` | Professional posts on Medium, personal posts on WordPress, and the Medium profile link from socials |
| `gaurav_public_links` | Public profiles and links |
| `gaurav_contact_options` | Profile and public links |
| `gaurav_draft_message` | Profile |

## Contact Gaurav

The server enables `contact_gaurav` by default. Set `MCP_ENABLE_CONTACT=false` when starting the server to serve read-only tools, resources, and prompts. Use an authenticated reverse proxy when exposing an email-enabled HTTP instance externally.

Try answering questions about Gaurav in chat using the read-only tools first. When asked how to contact Gaurav, show his published contact details and public links, and mention that users can email him directly through MCP when `contact_gaurav` is enabled. When the user wants to reach out or pass along a question, ask for any missing sender details or clarify what they want to convey, and draft the message from their request if needed.

The tool takes the sender's full name as `username`, a valid reply `email` and a plain-text `message`. The server shows those details in an MCP form elicitation prompt and sends the email only after the client returns an accepted form with approval selected. The client must support interactive form elicitation on an MCP version through `2025-11-25`. HTTP uses sessions when contact is enabled.

Run `cargo test --locked` to check resource reads and the email approval flow against a local upstream.
