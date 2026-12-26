import Link from "next/link";
import { Highlight } from "@/app/_utils/Highlight";
import { ArticleMetadata } from "./_meta";

export const blogPostRelease2_2: ArticleMetadata = {
  slug: "release-2.2",
  title: "nitrogql 2.2 release: native CLI, faster everything",
  shortDescription: `nitrogql 2.2 runs the CLI and the TypeScript content mapper as native code.
This release also makes file search and GraphQL loaders faster,
and makes loaders much more robust in watch mode.
`,
  publishDate: new Date("2026-12-27T00:00Z"),
  render,
};

function render() {
  return (
    <>
      <p>
        Today, we are happy to announce release of <strong>nitrogql 2.2</strong>
        !
      </p>
      <p>
        <b>nitrogql</b> is a toolchain for using GraphQL in TypeScript projects.
        The theme of 2.2 is <strong>performance</strong>: the CLI now runs as
        native code, and searching for GraphQL files takes much less time in
        large projects. This release also fixes many problems in the loaders for
        webpack, Rollup and Jest.
      </p>

      <h2 id="native-cli">The CLI is now native</h2>
      <p>
        nitrogql is written in Rust. Until now, the CLI was distributed as
        WebAssembly. From this release, the CLI and the experimental{" "}
        <Link href="/guides/typescript-content-mapper">
          TypeScript content mapper
        </Link>{" "}
        run as a <strong>native Node.js addon</strong>.
      </p>
      <p>
        In our benchmark with about 150 operation files,{" "}
        <code>nitrogql check</code> went from 317 ms to 87 ms.
      </p>
      <p>
        You don&apos;t need to change anything to use it. Just update{" "}
        <code>@nitrogql/cli</code>, and your package manager installs the addon
        for your platform as an optional dependency. The following platforms are
        supported:
      </p>
      <ul>
        <li>macOS (arm64, x64)</li>
        <li>Linux (arm64, x64), including Alpine Linux</li>
        <li>Windows (arm64, x64)</li>
      </ul>
      <p>
        On other platforms, or if optional dependencies are not installed, the
        CLI runs the WebAssembly version as before. If you run into a problem
        with the native version, you can go back to WebAssembly by setting an
        environment variable. Please also let us know by opening an issue!
      </p>
      <Highlight language="bash">
        {`NITROGQL_DISABLE_NATIVE=1 npx nitrogql check`}
      </Highlight>

      <h2 id="file-search">Faster search for GraphQL files</h2>
      <p>
        The CLI used to visit more directories than necessary to find your
        GraphQL files. For example, <code>schema: ./schema.graphql</code> made
        it look through the whole project, including <code>node_modules</code>.
        Now it only goes as deep as the glob can match.
      </p>
      <p>
        The effect depends on your configuration and the size of your project.
        In a real application with a large <code>node_modules</code>, this
        change alone reduced <code>nitrogql check</code> from 2.9 s to 0.4 s,
        even with the WebAssembly version.
      </p>
      <p>
        Globs in the configuration file can also contain nested braces now, such
        as <code>{"./{app/{a,b}.graphql,schema.graphql}"}</code>. There are two
        small changes to be aware of: character classes such as{" "}
        <code>[!a]</code> no longer match <code>/</code>, and a{" "}
        <code>{"}"}</code> without a matching <code>{"{"}</code> is an error.
      </p>

      <h2 id="runtime-documents">Faster GraphQL documents at runtime</h2>
      <p>
        When you import a <code>.graphql</code> file through a loader, it
        becomes a JavaScript module that contains the parsed document. This code
        has been improved in several ways:
      </p>
      <ul>
        <li>
          Documents are emitted as <code>JSON.parse</code> calls, which
          JavaScript engines parse faster than object literals. Unused documents
          can still be removed by tree shaking.
        </li>
        <li>Unused code for imported fragments is no longer emitted.</li>
        <li>
          Empty <code>arguments</code>, <code>directives</code> and{" "}
          <code>variableDefinitions</code> are omitted, as in graphql-js 17. If
          your code reads these fields of documents directly, make sure that it
          handles <code>undefined</code>.
        </li>
      </ul>

      <h2 id="loaders">More robust loaders</h2>
      <p>
        In watch mode, a mistake such as a typo in a fragment name could break
        the webpack loader and the Rollup plugin until you restarted the
        process. Such mistakes are now reported as normal errors, and the next
        build works once you fix them.
      </p>
      <p>There are more improvements to the loaders:</p>
      <ul>
        <li>
          Changes to the nitrogql configuration file are now reflected in watch
          mode.
        </li>
        <li>
          When multiple configuration files are used in one build, each GraphQL
          file is now always processed with its own configuration.
        </li>
        <li>
          <code>@nitrogql/jest-transform</code> no longer uses stale results
          from Jest&apos;s cache after you edit an imported GraphQL file or the
          configuration file. It also takes less time to start for each test
          file.
        </li>
        <li>
          Using different fragments with the same name in one document is now
          reported as an error. <code>nitrogql check</code> already reported
          this.
        </li>
      </ul>

      <h2 id="bug-fixes">Other bug fixes</h2>
      <ul>
        <li>
          <code>nitrogql check</code> now accepts integer literals for{" "}
          <code>ID</code> and <code>Float</code>, such as{" "}
          <code>{"user(id: 1)"}</code>. It also accepts <code>null</code> and
          single values for list types.
        </li>
        <li>
          Block strings (<code>{'"""'}</code>) are now processed as the GraphQL
          specification says: common indentation and blank lines at the start
          and the end are removed.
        </li>
        <li>
          Directives on variable definitions are no longer lost in documents
          emitted by loaders.
        </li>
        <li>
          Invalid Unicode escape sequences in strings are reported as syntax
          errors instead of crashing nitrogql.
        </li>
        <li>
          GraphQL files are no longer skipped when their directory contains a
          broken symbolic link.
        </li>
        <li>
          The content mapper recovers when you fix an invalid configuration
          file.
        </li>
      </ul>

      <h2 id="conclusion">Conclusion</h2>
      <p>
        nitrogql 2.2 is a drop-in update for most projects that makes your daily
        GraphQL development faster. Please try it out and let us know what you
        think on{" "}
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
