import type { Nodes } from "mdast";
import { Component, createContext, memo, useContext, useMemo, type ReactNode } from "react";
import ReactMarkdown, { type Components, type Options } from "react-markdown";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";
import { openLink } from "./bridge";
import { numberLinks } from "./numberLinks";

type Plugins = NonNullable<Options["remarkPlugins"]>;

/** The address of the repository that numbers in the text belong to, like "#196"; null: they are no links. */
export const Repo = createContext<string | null>(null);
const InLink = createContext(false);

const isWeb = (url: string | undefined): url is string => /^https?:\/\//i.test(url ?? "");

function LinkButton({ url, children }: { url: string; children: ReactNode }) {
  return (
    <button type="button" className="panel-link" title={`Open ${url}`} onClick={() => openLink(url)}>
      <InLink value={true}>{children}</InLink>
    </button>
  );
}

/** A link to an image: the picture itself would be loaded from the web. */
function ImageLink({ src, alt }: { src: string | undefined; alt: string | undefined }) {
  const inLink = useContext(InLink);
  const name = alt || src;
  return inLink || !isWeb(src) ? name : <LinkButton url={src}>{name}</LinkButton>;
}

/** Claude often puts an address in backticks. */
function Code({ children }: { children?: ReactNode }) {
  const inLink = useContext(InLink);
  const code = <code>{children}</code>;
  // The text of a code block ends with a line break: it never matches.
  return !inLink && typeof children === "string" && /^https?:\/\/\S+$/i.test(children) ? <LinkButton url={children}>{code}</LinkButton> : code;
}

const COMPONENTS: Components = {
  a: ({ href, children }) => (isWeb(href) ? <LinkButton url={href}>{children}</LinkButton> : <span>{children}</span>),
  code: ({ children }) => <Code>{children}</Code>,
  img: ({ src, alt }) => <ImageLink src={typeof src === "string" ? src : undefined} alt={alt} />,
  table: ({ children }) => (
    <div className="md-table">
      <table>{children}</table>
    </div>
  ),
};
const INLINE_COMPONENTS: Components = { ...COMPONENTS, p: ({ children }) => <>{children}</> };

const BLOCKS = ["blockQuote", "codeFenced", "codeIndented", "definition", "headingAtx", "htmlFlow", "list", "setextUnderline", "thematicBreak"];

/** Leaves the syntax of blocks as text: a question can begin with "2." */
function inlineOnly(this: { data: () => object }) {
  const data = this.data() as { micromarkExtensions?: object[] };
  (data.micromarkExtensions ??= []).push({ disable: { null: BLOCKS } });
}

/** Keeps what HTML would change: the lines of a block of HTML, and the numbers of a list, by which the user may answer. */
function asWritten() {
  return (tree: Nodes, file: { value: unknown }) => {
    const source = String(file.value);
    const walk = (node: Nodes, inText: boolean) => {
      if (node.type === "html" && !inText) node.data = { hName: "div", hProperties: { className: ["md-html"] }, hChildren: [{ type: "text", value: node.value }] };
      if (node.type === "listItem") {
        const number = /^\d+/.exec(source.slice(node.position?.start.offset));
        if (number) node.data = { hProperties: { value: number[0] } };
      }
      if ("children" in node) for (const child of node.children) walk(child, node.type === "paragraph" || inText);
    };
    walk(tree, false);
  };
}

// A single tilde is mostly a home folder.
const GFM: Plugins[number] = [remarkGfm, { singleTilde: false }];
const PLUGINS: Plugins = [GFM, remarkBreaks, asWritten];
const INLINE_PLUGINS: Plugins = [GFM, inlineOnly];

function useNumbers(plugins: Plugins): Plugins {
  const repo = useContext(Repo);
  return useMemo(() => (repo === null || !URL.canParse(repo) ? plugins : [...plugins, [numberLinks, repo]]), [plugins, repo]);
}

/** Shows a text as it is if it can't be formatted, such as one with thousands of nested quotes. Without this, the window would be blank. */
class OrPlain extends Component<{ text: string; children: ReactNode }, { failed: boolean }> {
  override state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  override render() {
    return this.state.failed ? <span className="md-plain">{this.props.text}</span> : this.props.children;
  }
}

// Memoized: the panel renders again with each key typed into an answer.
export const Markdown = memo(function Markdown({ text }: { text: string }) {
  return (
    <OrPlain key={text} text={text}>
      <ReactMarkdown remarkPlugins={useNumbers(PLUGINS)} components={COMPONENTS}>
        {text}
      </ReactMarkdown>
    </OrPlain>
  );
});

/** Bold, italics, code and links, for a text inside a line. */
export const InlineMarkdown = memo(function InlineMarkdown({ text }: { text: string }) {
  return (
    <OrPlain key={text} text={text}>
      <ReactMarkdown remarkPlugins={useNumbers(INLINE_PLUGINS)} components={INLINE_COMPONENTS}>
        {text}
      </ReactMarkdown>
    </OrPlain>
  );
});
