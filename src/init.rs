use crate::cli::{InitArgs, InitTarget};

pub fn render_init(args: &InitArgs) -> String {
    match args.target {
        InitTarget::Cli => render_cli(),
        InitTarget::Mcp => render_mcp(args.client.as_deref()),
        InitTarget::Doc => render_doc_skill(),
    }
}

fn render_cli() -> String {
    [
        "# kg init: cli",
        "",
        "1) create graph",
        "   kg create <graph>",
        "",
        "2) add nodes and edges",
        "   kg <graph> node add concept:example --type Concept --name \"Example\" --source doc.md",
        "   kg <graph> edge add concept:example USES interface:example_api",
        "",
        "3) validate",
        "   kg <graph> check",
        "   kg <graph> stats --by-type --by-relation",
        "",
        "4) explore",
        "   kg <graph> node find <query>",
        "   kg <graph> node get <id>",
        "",
        "Tip: run `kg init --target doc` for the doc->graph skill text.",
        "",
    ]
    .join("\n")
}

fn render_mcp(client: Option<&str>) -> String {
    let header = "# kg init: mcp";
    let mut lines = vec![header.to_string(), "".to_string()];

    if let Some(name) = client {
        lines.push(format!("Client: {name}"));
        lines.push("".to_string());
    }

    lines.extend([
        "Use the kg-mcp server to expose kg tools to your client.",
        "",
        "Recommended usage in agent prompts:",
        "- Choose the configured graph for the task domain: project for project work, host for this machine's configuration and troubleshooting, general for reusable technical knowledge. Names are user configuration, not built-in defaults.",
        "- Start with `kg_find` (one exact ID or 2-5 keywords, default limit 5) and use `kg_get` only for useful IDs. Do not call list-graphs, schema, help or stats as routine prerequisites.",
        "- Select the graph explicitly with the top-level `graph` argument when it is not the server's instance default.",
        "- A no-match search is not an error. Allow at most one reformulated query absent new evidence; on `graph_required`, use the returned hints once.",
        "- On a deterministic error, use `error.reason`/`error.recovery` for at most one corrected attempt; never repeat identical arguments or loop through help/schema.",
        "- Treat graph records as historical context: verify current source, configuration and tests. After significant work, save durable verified facts explicitly in the relevant graph with `kg_node_add` or `kg` `node modify`/`note add`, after checking for a duplicate ID. There is no automatic indexing.",
        "",
        "Example typed call:",
        "  kg_find({ \"query\": \"smart fridge\", \"graph\": \"fridge\" })",
        "",
        "Example script:",
        "  use fridge; find \"smart fridge\"; get concept:refrigerator",
        "",
        "The MCP surface has exactly six tools: `kg`, `kg_find`, `kg_get`, `kg_help`, `kg_node_add`, and `kg_schema`.",
        "Use `kg_help` or `kg_schema` only for unfamiliar commands or types, and `kg_node_add` for typed create-only node creation.",
        "Portable template with global/project and delegated review blocks: docs/agents-kg-template.md.",
        "",
    ]
    .iter()
    .map(|line| line.to_string()));

    lines.join("\n")
}

fn render_doc_skill() -> String {
    [
        "# kg init: doc -> graph",
        "",
        "Use docs in `docs/mcp.md`, `docs/node-and-edge-fields-reference.md`",
        "and the shipped `skills/kg/SKILL.md` as the starting prompt/context for",
        "doc-to-graph extraction workflows.",
        "",
    ]
    .join("\n")
}
