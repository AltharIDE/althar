// Written by `bun apps/native/scripts/syntax.ts` from packages/ui/src/lib/code/shiki.ts and Shiki's own grammars;
// never by hand.

use super::Ink;

/// The Shiki whose grammars and theme these are.
pub const SHIKI: &str = "4.6.0";

/// The kit's languages, as shiki.ts's table names them: each with the grammar it is, and every grammar it loads,
/// in the order its module registers them.
pub(crate) const LANGUAGES: &[(&str, &str, &[&str])] = &[
    ("typescript", "typescript", &["typescript"]),
    ("tsx", "tsx", &["tsx"]),
    ("javascript", "javascript", &["javascript"]),
    ("jsx", "jsx", &["jsx"]),
    ("json", "json", &["json"]),
    ("jsonc", "jsonc", &["jsonc"]),
    ("css", "css", &["css"]),
    ("scss", "scss", &["css", "scss"]),
    ("html", "html", &["javascript", "css", "html"]),
    ("markdown", "markdown", &["markdown"]),
    ("sql", "sql", &["sql"]),
    ("shellscript", "shellscript", &["shellscript"]),
    ("python", "python", &["python"]),
    ("yaml", "yaml", &["yaml"]),
    ("toml", "toml", &["toml"]),
    ("rust", "rust", &["rust"]),
    ("go", "go", &["go"]),
    ("swift", "swift", &["swift"]),
    ("kotlin", "kotlin", &["kotlin"]),
    ("java", "java", &["java"]),
    ("ruby", "ruby", &["javascript", "css", "html", "javascript", "css", "haml", "java", "xml", "sql", "javascript", "typescript", "jsx", "tsx", "graphql", "css", "regexp", "c", "glsl", "cpp-macro", "regexp", "c", "glsl", "cpp", "c", "javascript", "shellscript", "c", "lua", "yaml", "ruby"]),
    ("c", "c", &["c"]),
    ("cpp", "cpp", &["regexp", "c", "glsl", "cpp-macro", "regexp", "c", "glsl", "cpp"]),
    ("csharp", "csharp", &["csharp"]),
    ("php", "php", &["javascript", "css", "html", "java", "xml", "sql", "javascript", "json", "css", "php"]),
    ("diff", "diff", &["diff"]),
    ("xml", "xml", &["java", "xml"]),
    ("graphql", "graphql", &["javascript", "typescript", "jsx", "tsx", "graphql"]),
    ("ini", "ini", &["ini"]),
    ("vue", "vue", &["css", "javascript", "typescript", "json", "javascript", "css", "html", "javascript", "css", "html", "html-derivative", "markdown-vue", "vue-directives", "vue-interpolations", "javascript", "vue-sfc-style-variable-injection", "vue"]),
    ("svelte", "svelte", &["javascript", "typescript", "css", "postcss", "svelte"]),
    ("dockerfile", "docker", &["docker"]),
    ("make", "make", &["make"]),
];

/// Each grammar, by its name: Shiki's registration of it, as JSON.
pub(crate) const GRAMMARS: &[(&str, &str)] = &[
    ("c", include_str!("../../assets/syntax/grammars/c.json")),
    ("cpp", include_str!("../../assets/syntax/grammars/cpp.json")),
    ("cpp-macro", include_str!("../../assets/syntax/grammars/cpp-macro.json")),
    ("csharp", include_str!("../../assets/syntax/grammars/csharp.json")),
    ("css", include_str!("../../assets/syntax/grammars/css.json")),
    ("diff", include_str!("../../assets/syntax/grammars/diff.json")),
    ("docker", include_str!("../../assets/syntax/grammars/docker.json")),
    ("glsl", include_str!("../../assets/syntax/grammars/glsl.json")),
    ("go", include_str!("../../assets/syntax/grammars/go.json")),
    ("graphql", include_str!("../../assets/syntax/grammars/graphql.json")),
    ("haml", include_str!("../../assets/syntax/grammars/haml.json")),
    ("html", include_str!("../../assets/syntax/grammars/html.json")),
    ("html-derivative", include_str!("../../assets/syntax/grammars/html-derivative.json")),
    ("ini", include_str!("../../assets/syntax/grammars/ini.json")),
    ("java", include_str!("../../assets/syntax/grammars/java.json")),
    ("javascript", include_str!("../../assets/syntax/grammars/javascript.json")),
    ("json", include_str!("../../assets/syntax/grammars/json.json")),
    ("jsonc", include_str!("../../assets/syntax/grammars/jsonc.json")),
    ("jsx", include_str!("../../assets/syntax/grammars/jsx.json")),
    ("kotlin", include_str!("../../assets/syntax/grammars/kotlin.json")),
    ("lua", include_str!("../../assets/syntax/grammars/lua.json")),
    ("make", include_str!("../../assets/syntax/grammars/make.json")),
    ("markdown", include_str!("../../assets/syntax/grammars/markdown.json")),
    ("markdown-vue", include_str!("../../assets/syntax/grammars/markdown-vue.json")),
    ("php", include_str!("../../assets/syntax/grammars/php.json")),
    ("postcss", include_str!("../../assets/syntax/grammars/postcss.json")),
    ("python", include_str!("../../assets/syntax/grammars/python.json")),
    ("regexp", include_str!("../../assets/syntax/grammars/regexp.json")),
    ("ruby", include_str!("../../assets/syntax/grammars/ruby.json")),
    ("rust", include_str!("../../assets/syntax/grammars/rust.json")),
    ("scss", include_str!("../../assets/syntax/grammars/scss.json")),
    ("shellscript", include_str!("../../assets/syntax/grammars/shellscript.json")),
    ("sql", include_str!("../../assets/syntax/grammars/sql.json")),
    ("svelte", include_str!("../../assets/syntax/grammars/svelte.json")),
    ("swift", include_str!("../../assets/syntax/grammars/swift.json")),
    ("toml", include_str!("../../assets/syntax/grammars/toml.json")),
    ("tsx", include_str!("../../assets/syntax/grammars/tsx.json")),
    ("typescript", include_str!("../../assets/syntax/grammars/typescript.json")),
    ("vue", include_str!("../../assets/syntax/grammars/vue.json")),
    ("vue-directives", include_str!("../../assets/syntax/grammars/vue-directives.json")),
    ("vue-interpolations", include_str!("../../assets/syntax/grammars/vue-interpolations.json")),
    ("vue-sfc-style-variable-injection", include_str!("../../assets/syntax/grammars/vue-sfc-style-variable-injection.json")),
    ("xml", include_str!("../../assets/syntax/grammars/xml.json")),
    ("yaml", include_str!("../../assets/syntax/grammars/yaml.json")),
];

/// The kit's theme, as Shiki resolved it.
pub(crate) const THEME: &str = include_str!("../../assets/syntax/theme.json");

/// What each of the theme's stand-in colours is: the ink it draws with, where it is one.
pub(crate) const INKS: &[(&str, Option<Ink>)] = &[
    ("#00000001", None),
    ("#00000002", None),
    ("#00000003", Some(Ink::Comment)),
    ("#00000004", Some(Ink::Punct)),
    ("#00000005", Some(Ink::Keyword)),
    ("#00000006", Some(Ink::String)),
    ("#00000007", Some(Ink::Fn)),
    ("#00000008", Some(Ink::Type)),
    ("#00000009", Some(Ink::Deleted)),
    ("#0000000a", Some(Ink::Inserted)),
];
