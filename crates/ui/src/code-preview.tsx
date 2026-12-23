import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import {
  Button,
  CodeBlockActions,
  CodeBlockContent,
  CodeBlockCopyButton,
  CodeBlockFooter,
  CodeBlockHeader,
  CodeBlockTitle,
  CodeBlockView,
  type TextViewCodeBlock,
} from "nsh-glyph";
import { languageLabel } from "./file-types";
import { WithTooltip } from "./ui-kit";

const LINE_WINDOW = 400;

function codeLinesOf(code: string): string[] {
  const lines = code.replace(/\r\n?/g, "\n").split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") {
    lines.pop();
  }
  return lines;
}

export function CodePreview(props: {
  code: string;
  fileName: string;
  language: string | null;
  testID?: string;
}) {
  const visibleLines = signal(LINE_WINDOW);
  const wrap = signal(false);
  const language = () => props.language;
  const total = () => codeLinesOf(props.code).length;
  const shownCount = () => Math.min(visibleLines(), total());
  const shownCode = () => codeLinesOf(props.code).slice(0, shownCount()).join("\n");
  const wrapLabel = () =>
    wrap()
      ? t("components.code_preview.unwrap_accessible", {
          file: props.fileName,
        })
      : t("components.code_preview.wrap_accessible", {
          file: props.fileName,
        });
  return (
    <CodeBlockView
      testID={props.testID ?? "file-code-block"}
      class="w-full min-w-0"
    >
      <CodeBlockHeader>
        <CodeBlockTitle title={props.fileName} />
        <CodeBlockActions>
          <Text
            testID="file-code-language"
            class="font-mono text-meta text-muted-foreground"
          >
            {languageLabel(language())}
          </Text>
          <WithTooltip label={wrapLabel()} placement="bottom" align="end">
            <Button
              label={null}
              icon="text-align-left"
              variant={wrap() ? "secondary" : "ghost"}
              size="icon-xs"
              testID="file-code-wrap"
              accessibilityLabel={wrapLabel()}
              accessibilityState={{ pressed: wrap() }}
              onPress={() => wrap.update((value) => !value)}
            />
          </WithTooltip>
          <CodeBlockCopyButton
            value={props.code}
            accessibilityLabel={t("components.code_preview.copy_accessible", {
              file: props.fileName,
            })}
          />
        </CodeBlockActions>
      </CodeBlockHeader>
      <CodeBlockContent
        code={shownCode()}
        language={language()}
        lineNumbers
        wrap={wrap()}
      />
      <If when={total() > shownCount()}>
        <CodeBlockFooter>
          <Text class="font-mono text-meta text-muted-foreground">
            {t("components.code_preview.showing_first", {
              shown: shownCount(),
              total: total(),
            })}
          </Text>
          <Button
            label={t("components.code_preview.load_more")}
            icon="chevron-down"
            variant="outline"
            size="xs"
            accessibilityLabel={t("components.code_preview.load_more_accessible")}
            onPress={() => visibleLines.update((value) => value + LINE_WINDOW)}
          />
        </CodeBlockFooter>
      </If>
    </CodeBlockView>
  );
}

export function MarkdownCodeBlock(props: { block: TextViewCodeBlock }) {
  const wrap = signal(true);
  const language = () => props.block.language ?? null;
  const label = () => language() || t("components.code_preview.plain_text");
  const wrapLabel = () =>
    wrap()
      ? t("components.code_preview.unwrap_accessible", { file: label() })
      : t("components.code_preview.wrap_accessible", { file: label() });
  return (
    <View testID="markdown-code-block" class="w-full min-w-0">
      <CodeBlockView class="w-full min-w-0">
        <CodeBlockHeader>
          <CodeBlockTitle title={language() || t("components.code_preview.plain_text")} />
          <CodeBlockActions>
            <WithTooltip label={wrapLabel()} placement="bottom" align="end">
              <Button
                label={null}
                icon="text-align-left"
                variant={wrap() ? "secondary" : "ghost"}
                size="icon-xs"
                testID="markdown-code-wrap"
                accessibilityLabel={wrapLabel()}
                accessibilityState={{ pressed: wrap() }}
                onPress={() => wrap.update((value) => !value)}
              />
            </WithTooltip>
            <CodeBlockCopyButton
              value={props.block.code}
              accessibilityLabel={t("components.code_preview.copy_accessible", {
                file: label(),
              })}
            />
          </CodeBlockActions>
        </CodeBlockHeader>
        <CodeBlockContent
          code={props.block.code}
          language={language()}
          lineNumbers
          wrap={wrap()}
        />
      </CodeBlockView>
    </View>
  );
}
