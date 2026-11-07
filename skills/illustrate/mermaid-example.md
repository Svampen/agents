# Mermaid example

The pattern for a markdown doc: heading, diagram, caption, numbered steps matching the diagram, source line. Place it right next to the section it shows.

## How a request is handled

```mermaid
flowchart LR
    A["1. Client"] --> B["2. API gateway"]
    B --> C["3. Service"]
    C --> D[("4. Database")]
    C --> E["5. Queue"]
```

*Figure: a request travels from the client to the service, which stores data and queues follow-up work.*

1. The client sends a request.
2. The API gateway checks it and forwards it.
3. The service does the work.
4. The service reads and writes the database.
5. The service puts follow-up work on the queue.

Renders: "Request handling" in this doc. Non-normative: the text is authoritative.

## Avoid

- `%%{init: ...}%%` directives and themes. They break on some renderers and clash with dark mode.
- HTML in labels (`<br/>`, `<b>`). Use short labels instead.
- `click` handlers and links inside the diagram. They do not run on GitHub or Gitea.
- More than about 8 nodes. Split into several diagrams.
- Hard-coded fill or stroke colours (`style`, `classDef` with `fill:#fff`). They become unreadable in dark mode.
- Unquoted labels with punctuation (parentheses, colons, slashes). Quote them.
