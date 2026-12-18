# Connecting a desktop app to ahornblatt studio over MCP

> **Enterprise** – ahornblatt studio is not part of the open source distribution.

ahornblatt studio is an MCP server. A desktop app (an MCP client with its own model) can read, edit and
try out the agents of a workspace. State of 2026-12-11 (0.3.5-dev). See also chapter 16 of the
[user guide](user-guide/16-ahornblatt-studio.md).

## What you need

1. A reachable studio.
2. The MCP token of the studio.
3. A workspace open in the studio's web UI. The tools work on that workspace and on its active tab.
4. A client that speaks MCP over Streamable HTTP and can send an `Authorization` header (or a bridge, see below).

## 1. Reach the studio

**Studio in the cluster** – forward the port and keep the command running:

```bash
kubectl -n ahornblatt-studio port-forward svc/ahornblatt-studio 8090:80
```

**Studio running locally** – use its own address, by default `http://127.0.0.1:8090`.

The endpoint is then `http://127.0.0.1:8090/mcp`, and the web UI is `http://127.0.0.1:8090`.

Through a public tunnel the app must also pass the sign-in in front of the tunnel (for Cloudflare Access
typically a service token sent as additional headers).

## 2. Get the token

In the web UI click **Agent** in the header, then **Show** and **Copy**.

The studio makes a new token at every start, so also after every update. To keep one, set
`AHORNBLATT_STUDIO_MCP_TOKEN` (or `serve --mcp-token`) on the studio. `studio deploy` does not set it.

Do not put the token into a repository.

## 3. Configure the client

### Claude Code

The **Agent** dialog shows the ready command:

```bash
claude mcp add --transport http ahornblatt-studio http://127.0.0.1:8090/mcp \
  --header "Authorization: Bearer <token>"
```

### A desktop app that only starts local (stdio) servers, e.g. Claude Desktop

Use the bridge `mcp-remote` (third party, needs Node.js; this configuration has not been tried against
the studio). In Claude Desktop the file is `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "ahornblatt-studio": {
      "command": "npx",
      "args": ["-y", "mcp-remote", "http://127.0.0.1:8090/mcp", "--header", "Authorization:${AUTH_HEADER}"],
      "env": { "AUTH_HEADER": "Bearer <token>" }
    }
  }
}
```

Restart the app afterwards.

### Your own app

| | |
|---|---|
| Transport | Streamable HTTP, `POST /mcp`, one JSON-RPC message per request (no batches) |
| Authentication | `Authorization: Bearer <token>`; without it `401` |
| Methods | `initialize`, `tools/list`, `tools/call` |
| Session | `initialize` returns the header `Mcp-Session-Id`; send it on later requests. `404` means: initialize again. `DELETE /mcp` ends the session |
| Client name | `clientInfo.name` of `initialize` labels your edits (`mcp:<name>`) and appears in the status bar |

Quick check of address and token:

```bash
curl -i http://127.0.0.1:8090/mcp \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"desktop-app","version":"0.1"}}}'
```

## What the app can do

| Area | Tools |
|---|---|
| Read | `list_workspace`, `list_specs`, `read_spec`, `read_file`, `list_node_kinds`, `get_schema` |
| Edit the graph | `add_node`, `remove_node`, `connect`, `disconnect`, `move_node`, `set_params`, `set_field` |
| Specs and files | `create_spec`, `add_resource`, `remove_resource`, `write_file`, `write_harness`, `save_spec`, `validate` |
| Try out | `run_spec` (a preview run inside the studio, with the studio's model keys – it costs model tokens) |
| Tool packages | `list_tool_packages`, `new_tool_package`, `build_tool_package` |

`tools/list` is authoritative; it returns names, descriptions and input schemas.

Not available over this connection: deploying, rollback, pause and resume, testing a deployed agent,
setting secrets, publishing tool packages, and chatting with the studio's assistant. Those belong to the
assistant; other clients reach it over A2A (`/a2a`, with its own token – see the user guide).

## Suggested instructions for the app's model

> You work on agent specs in ahornblatt studio through its tools. Start with `list_workspace` and
> `read_spec`. Read `get_schema` and `list_node_kinds` before you add or change nodes. Run `validate`
> after changes and before `save_spec`. Ask me before you overwrite a file, change a harness, remove
> nodes or resources, or call `run_spec`.

## Security

- **The studio asks for no approval on this connection.** What the app calls is executed. Let the app
  confirm every writing call and `run_spec`.
- The web UI and API of the studio have no sign-in of their own: whoever reaches the port can also read
  the token. Use a port forward or a tunnel with its own sign-in, never an open port.
