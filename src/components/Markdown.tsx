// Draws parsed Markdown as ordinary elements, never as injected HTML. Covers what the guides in
// docs/help/ use. Links within a guide scroll; others stay as text, since the app opens no web pages.
import type { Token, Tokens } from "marked";
import { Fragment } from "react";
import { plain, slug } from "../lib/docs";

type Props = { tokens: Token[]; idPrefix: string; onAnchor: (anchor: string) => void };

function inline(tokens: Token[] | undefined, onAnchor: Props["onAnchor"]): React.ReactNode {
  return (tokens ?? []).map((token, i) => {
    const t = token as Tokens.Generic;
    const inner = t.tokens ? inline(t.tokens, onAnchor) : (t.text as string);
    switch (t.type) {
      case "strong":
        return <strong key={i}>{inner}</strong>;
      case "em":
        return <em key={i}>{inner}</em>;
      case "codespan":
        return <code key={i}>{t.text}</code>;
      case "br":
        return <br key={i} />;
      case "link": {
        const href = t.href as string;
        if (!href.startsWith("#")) return <Fragment key={i}>{inner}</Fragment>;
        return (
          <a key={i} href={href} onClick={(e) => (e.preventDefault(), onAnchor(href.slice(1)))}>
            {inner}
          </a>
        );
      }
      default:
        return <Fragment key={i}>{inner}</Fragment>;
    }
  });
}

function block(token: Token, key: number, props: Props): React.ReactNode {
  const { idPrefix, onAnchor } = props;
  switch (token.type) {
    case "heading": {
      const { depth, tokens } = token as Tokens.Heading;
      const Tag = `h${Math.min(depth, 4)}` as "h1";
      return <Tag key={key} id={`${idPrefix}-${slug(plain(tokens))}`}>{inline(tokens, onAnchor)}</Tag>;
    }
    case "paragraph":
      return <p key={key}>{inline((token as Tokens.Paragraph).tokens, onAnchor)}</p>;
    case "text":
      return <Fragment key={key}>{inline((token as Tokens.Text).tokens ?? [token], onAnchor)}</Fragment>;
    case "blockquote":
      return <blockquote key={key}>{(token as Tokens.Blockquote).tokens.map((t, i) => block(t, i, props))}</blockquote>;
    case "list": {
      const list = token as Tokens.List;
      const Tag = list.ordered ? "ol" : "ul";
      return <Tag key={key}>{list.items.map((item, i) => <li key={i}>{item.tokens.map((t, j) => block(t, j, props))}</li>)}</Tag>;
    }
    case "code":
      return <pre key={key}><code>{(token as Tokens.Code).text}</code></pre>;
    case "table": {
      const table = token as Tokens.Table;
      return (
        <div key={key} className="md-table">
          <table>
            <thead>
              <tr>{table.header.map((cell, i) => <th key={i} scope="col">{inline(cell.tokens, onAnchor)}</th>)}</tr>
            </thead>
            <tbody>
              {table.rows.map((row, i) => (
                <tr key={i}>{row.map((cell, j) => <td key={j}>{inline(cell.tokens, onAnchor)}</td>)}</tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    }
    case "hr":
      return <hr key={key} />;
    default:
      return null;
  }
}

export function Markdown(props: Props) {
  return <div className="md">{props.tokens.map((t, i) => block(t, i, props))}</div>;
}
