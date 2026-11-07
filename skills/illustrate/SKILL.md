---
name: illustrate
description: Makes or updates an illustration for a repository's docs, either a Mermaid diagram inside a markdown doc or a self-contained HTML/SVG explainer page. Use it when writing an architecture or design doc, when explaining "how this works" or "how this will work", or when a change alters architecture that an existing illustration shows and the picture must be updated in the same change.
---

# Illustrate

Pictures for repository docs. The reader is very visual and scans. Long text is fine; the picture adds to it and never replaces it.

## When

- Every architecture or design doc has an illustration. Required.
- A change that alters architecture updates the illustration in the same change, so it never goes stale.
- Elsewhere, only when a picture clearly helps.
- Never draw it in chat. Illustrations live in the repo. Your final message names the file path.

## Choose the form

- **Mermaid** in the markdown doc: deep, technical architecture (components, data flow, sequences) read alongside the text.
- **HTML/SVG explainer page**: user-friendly "how this works / how it will work" stories. The user prefers these and views them in a browser or a live HTML preview pane.
- Unsure and it is for the user: pick the explainer.

## Where files go

- Explainers: `docs/explainers/<topic>.html` in the repo being documented. One topic per file, kebab-case names. Copy [template.html](template.html) and keep its shared look (CSS variables, light and dark).
- Mermaid: a fenced `mermaid` block inside the doc it illustrates, right next to the section it shows. See [mermaid-example.md](mermaid-example.md).
- Link each explainer from the related doc.

## Style rules

- **One idea per picture**, with a visible caption.
- **Text alongside.** The picture never carries meaning the text lacks. For flows, put numbered prose steps next to the diagram, numbers matching the diagram.
- **Name the source.** Each diagram says which doc sections or source files it renders, marked non-normative: "Renders section X; the text is authoritative."
- **Keep it simple.** A handful of boxes beats a dense map. Split into several figures rather than one crowded one.
- **Light and dark.** Colours come from CSS variables switched by `prefers-color-scheme`. SVG strokes and fills use `currentColor` or the variables, never hard-coded black or white.
- **Accessible.** Every SVG has `role="img"` and an `aria-label` stating the idea in one sentence. Text contrast is readable in both schemes.
- **Readable.** Left-aligned text, line height about 1.6, no justified text, no italic body text.
- **Self-contained.** One HTML file, inline CSS and SVG. No external fetches, fonts, CDNs or network scripts. Animation is optional and CSS only; the meaning must survive with animation off and under `prefers-reduced-motion`.
- **Mermaid.** Plain `flowchart` (or `sequenceDiagram`) syntax that renders on GitHub and Gitea. No themes or init directives, no click handlers, no HTML in labels. Short labels; quote labels with punctuation.

## Updating

- When code or design changes what a picture shows, update the picture, caption, steps and source note together.
- If the picture is no longer true and you cannot fix it, remove it rather than leave it wrong. Remove links to it too.

## Check before done

- [ ] Explainer opens in a browser offline (no network requests).
- [ ] Looks right in light and dark (toggle the OS setting or devtools emulation of `prefers-color-scheme`).
- [ ] Caption and `aria-label` present.
- [ ] Step numbers match the diagram numbers.
- [ ] Source note present and marked non-normative.
- [ ] Mermaid previews (or at least parses) in a Markdown preview.
- [ ] Explainer linked from the related doc; final message names the file path.
