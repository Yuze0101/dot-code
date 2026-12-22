import { signal, Text } from "nsh";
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
} from "nsh-glyph";
import { languageLabel } from "./file-types";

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
  const language = () => props.language;
  const total = () => codeLinesOf(props.code).length;
  const shownCount = () => Math.min(visibleLines(), total());
  const shownCode = () => codeLinesOf(props.code).slice(0, shownCount()).join("\n");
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
      <CodeBlockContent
        code={shownCode()}
        language={language()}
        lineNumbers
        wrap={false}
      />
      <If when={total() > shownCount()}>
        <CodeBlockFooter>
          <Text class="font-mono text-[11px] text-muted-foreground">
            {t("components.code_preview.showing_first", {
              shown: shownCount(),
              total: total(),
            })}
          </Text>
          <Button
            label={t("components.code_preview.load_more")}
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
