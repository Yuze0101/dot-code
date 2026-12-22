import { platform, Scroll, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Button,
  CodeBlockActions,
  CodeBlockContent,
  CodeBlockCopyButton,
  CodeBlockHeader,
  CodeBlockTitle,
  CodeBlockView,
} from "nsh-glyph";
import {
  countCodeLines,
  displayCodeToken,
  highlightCode,
  highlightLanguage,
  type CodeLine,
  type CodeTokenKind,
} from "./code-highlight";
import { languageLabel } from "./file-types";

const TOKEN_CLASS: Record<CodeTokenKind, string> = {
  plain: "text-foreground",
  keyword: "font-semibold text-code-keyword",
  string: "text-code-string",
  comment: "text-code-comment",
  number: "text-code-constant",
  constant: "text-code-constant",
  tag: "text-code-tag",
  attribute: "text-code-constant",
  function: "text-code-tag",
  punctuation: "text-muted-foreground",
};

const LINE_WINDOW = 400;

export function CodePreview(props: {
  code: string;
  fileName: string;
  language: string | null;
  testID?: string;
}) {
  const cache: { key: string; lines: CodeLine[] } = { key: "", lines: [] };
  const visibleLines = signal(LINE_WINDOW);
  const language = () => highlightLanguage(props.language);
  const shownLines = () => {
    const limit = visibleLines();
    const key = `${language() ?? ""}\u0000${limit}\u0000${props.code}`;
    if (cache.key !== key) {
      cache.key = key;
      cache.lines = highlightCode(props.code, language(), limit);
    }
    return cache.lines;
  };
  const total = () => countCodeLines(props.code);
  const shown = () => shownLines().length;
  const countLabel = () =>
    shown() === total()
      ? t("components.code_preview.lines_total", { count: total() })
      : t("components.code_preview.showing_first", {
          shown: shown(),
          total: total(),
        });
  return (
    <CodeBlockView
      testID={props.testID ?? "file-code-block"}
      class="w-full min-w-0"
    >
      <CodeBlockHeader>
        <CodeBlockTitle title={`${languageLabel(language())} · ${props.fileName}`} />
        <CodeBlockActions>
          <Text
            testID="file-code-language"
            class="font-mono text-[11px] text-muted-foreground"
          >
            {languageLabel(language())}
          </Text>
          <CodeBlockCopyButton
            value={props.code}
            accessibilityLabel={t("components.code_preview.copy_accessible", {
              file: props.fileName,
            })}
          />
        </CodeBlockActions>
      </CodeBlockHeader>
      <CodeBlockContent language={language()} class="w-full min-w-0">
        <Scroll
          horizontal
          scrollbar={platform.idiom !== "terminal"}
          class="w-full min-w-0"
        >
          <View class="flex w-fit flex-col p-2" testID="file-code-lines">
            {shownLines().map((tokens, lineIndex) => (
              <View class="flex w-fit flex-row items-start gap-2">
                <Text class="w-8 shrink-0 select-none text-right font-mono text-[11px] tabular-nums leading-relaxed text-muted-foreground">
                  {lineIndex + 1}
                </Text>
                <View class="flex shrink-0 flex-row whitespace-nowrap font-mono text-xs leading-relaxed">
                  {tokens.length === 0 ? (
                    <Text class="text-foreground">{"\u00a0"}</Text>
                  ) : (
                    tokens.map((token) => (
                      <Text class={`${TOKEN_CLASS[token.kind]} whitespace-nowrap`}>
                        {displayCodeToken(token.text)}
                      </Text>
                    ))
                  )}
                </View>
              </View>
            ))}
          </View>
        </Scroll>
        <View class="flex flex-row flex-wrap items-center gap-2 border-t border-border px-2 py-1.5">
          <Text class="font-mono text-[11px] text-muted-foreground">
            {countLabel()}
          </Text>
          {total() > shown() ? (
            <Button
              label={t("components.code_preview.load_more")}
              variant="outline"
              size="xs"
              accessibilityLabel={t("components.code_preview.load_more_accessible")}
              onPress={() => visibleLines.update((value) => value + LINE_WINDOW)}
            />
          ) : null}
        </View>
      </CodeBlockContent>
    </CodeBlockView>
  );
}
