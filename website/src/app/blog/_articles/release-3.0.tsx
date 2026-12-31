import Link from "next/link";
import { Highlight } from "@/app/_utils/Highlight";
import { ArticleMetadata } from "./_meta";

export const blogPostRelease3_0: ArticleMetadata = {
  slug: "release-3.0",
  title:
    "nitrogql 3.0 release: native-only CLI, new parser, three times faster",
  shortDescription: `nitrogql 3.0 drops the WebAssembly build of the CLI, which now always runs as native code.
With a new parser and multi-threaded processing, nitrogql check and generate are about three times faster than in 2.2.
`,
  // TODO: set to the release date
  publishDate: new Date("2027-01-01T00:00Z"),
  render,
};

function render() {
  return (
    <>
      <p>
        Today, we are happy to announce release of <strong>nitrogql 3.0</strong>
        !
      </p>
      <p>
        <b>nitrogql</b> is a toolchain for using GraphQL in TypeScript projects.
        In 2.2, the CLI started running as native code. In 3.0, we go all the
        way: the WebAssembly build of the CLI is gone, which is why this is a
        major version bump. Without it, we could replace the GraphQL parser and
        let the CLI use multiple threads, which makes it about{" "}
        <strong>three times faster</strong> than 2.2.
      </p>

      <h2 id="native-only">The CLI is native only</h2>
      <p>
        The CLI and the experimental{" "}
        <Link href="/guides/typescript-content-mapper">
          TypeScript content mapper
        </Link>{" "}
        now always run as a native Node.js addon. It is installed as an optional
        dependency of <code>@nitrogql/cli</code>, and is available on the
        following platforms:
      </p>
      <ul>
        <li>macOS (arm64, x64)</li>
        <li>Linux (arm64, x64), including Alpine Linux</li>
        <li>Windows (arm64, x64)</li>
      </ul>
      <p>
        If you use one of these and your package manager installs optional
        dependencies, you don&apos;t need to change anything. Otherwise, please
        note the following:
      </p>
      <ul>
        <li>
          The CLI no longer runs on other platforms, including in-browser
          environments such as StackBlitz.
        </li>
        <li>
          The CLI no longer runs without optional dependencies, for example
          after <code>npm install --omit=optional</code>, or with a{" "}
          <code>node_modules</code> copied from another platform. In that case
          it tells you what is missing.
        </li>
        <li>
          The <code>NITROGQL_DISABLE_NATIVE</code> and{" "}
          <code>NITROGQL_FS_SCOPE</code> environment variables no longer have
          any effect.
        </li>
      </ul>
      <p>
        The loaders for webpack, Rollup and Jest still run as WebAssembly, so
        they work everywhere as before.
      </p>

      <h2 id="new-parser">A new GraphQL parser</h2>
      <p>
        nitrogql now parses GraphQL with{" "}
        <a
          href="https://github.com/oxc-project/oxc-graphql-parser"
          target="_blank"
        >
          oxc-graphql-parser
        </a>
        . Parsing is several times faster, and the WebAssembly module of the
        loaders is smaller.
      </p>
      <p>
        The new parser follows the GraphQL specification more closely. Some
        invalid documents that 2.x accepted are now syntax errors:
      </p>
      <ul>
        <li>
          <code>1.</code> as a number, <code>union A =</code> without members,
          and variables in default values
        </li>
        <li>
          Extensions that extend nothing, such as <code>extend enum A</code>
        </li>
        <li>
          An <code>#import</code> that spans multiple lines, or that is followed
          by something other than a comment on the same line
        </li>
        <li>Documents nested deeper than 200 levels</li>
      </ul>
      <p>
        Write one <code>#import</code> per line:
      </p>
      <Highlight language="graphql">
        {`#import UserProfile from "./profile.graphql"
#import UserAvatar from "./avatar.graphql"`}
      </Highlight>
      <p>
        Messages of syntax errors have changed a little, such as{" "}
        <code>expected a Selection</code> instead of{" "}
        <code>expected Selection</code>. Error codes are the same. Object types
        without fields and unions without members are reported with new error
        codes,{" "}
        <Link href="/references/error-codes#nitrogql3017">nitrogql3017</Link>{" "}
        and{" "}
        <Link href="/references/error-codes#nitrogql3018">nitrogql3018</Link>.
      </p>

      <h2 id="faster-cli">A faster CLI</h2>
      <p>
        The CLI now searches for files, reads, parses and checks operations, and
        generates and writes files with multiple threads. Checking and type
        generation also do much less work than before.
      </p>
      <p>
        In our benchmark with a 15,000-line schema and 300 GraphQL files on a
        4-core machine, <code>nitrogql check</code> went from 130 ms to 43 ms,
        and <code>nitrogql check generate</code> went from 361 ms to 104 ms, not
        counting the startup of Node.js. The generated files are exactly the
        same as in 2.2.
      </p>
      <p>
        <code>nitrogql generate</code> now builds all files in memory before
        writing them. If generation fails, it no longer leaves some files
        updated and others not.
      </p>

      <h2 id="other-changes">Other changes</h2>
      <ul>
        <li>
          When a GraphQL file cannot be read, the error now tells which file it
          is.
        </li>
        <li>
          <code>extend union A @a</code> and <code>extend schema @a</code> are
          printed as valid GraphQL.
        </li>
        <li>
          A comment at the end of a file without a trailing newline is accepted.
        </li>
        <li>
          With <code>NITROGQL_DEBUG</code>, <code>@nitrogql/rollup-plugin</code>{" "}
          prints the log of the loader, as <code>@nitrogql/graphql-loader</code>{" "}
          does.
        </li>
        <li>
          <code>@nitrogql/core</code> no longer exports <code>setMemory</code>,{" "}
          <code>initConfigNamespace</code> and{" "}
          <code>initContentMapperNamespace</code>, which only the WebAssembly
          build used.
        </li>
      </ul>

      <h2 id="conclusion">Conclusion</h2>
      <p>
        For most projects, upgrading to nitrogql 3.0 only takes updating the
        packages, and makes your GraphQL workflow faster. If the new parser
        reports errors in documents that used to work, please check the list
        above. Let us know what you think on{" "}
        <a href="https://github.com/uhyo/nitrogql/issues" target="_blank">
          GitHub Issues
        </a>
        .
      </p>
      <p>
        Most of the improvements in this release were contributed by{" "}
        <a href="https://github.com/tomocrafter" target="_blank">
          tomocrafter
        </a>
        , with a fix from{" "}
        <a href="https://github.com/Beehtrix" target="_blank">
          Beehtrix
        </a>
        . Thank you very much!
      </p>
      <hr />

      <p>
        <em>
          nitrogql is developed by{" "}
          <a href="https://x.com/uhyo_" target="_blank">
            uhyo
          </a>
          . Contribution is more than welcome!
        </em>
      </p>
    </>
  );
}
