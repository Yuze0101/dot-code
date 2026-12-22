import { platform, Text, View } from "nsh";
import { PixelIcon } from "nsh-glyph";
import { fileTypeDescriptor } from "./file-types";

export function FileTypeIcon(props: {
  path: string;
  directory?: boolean;
  size?: "xs" | "sm" | "md" | "lg";
  tone?: "default" | "muted" | "primary" | "danger";
  label?: string | null;
  scope?: string;
  testID?: string;
}) {
  const descriptor = () => fileTypeDescriptor(props.path, props.directory === true);
  const testID = () =>
    props.testID ??
    `file-type-${props.scope ? `${props.scope}-` : ""}${descriptor().type}`;
  if (platform.idiom === "terminal") {
    return (
      <View
        testID={testID()}
        class="flex w-4 shrink-0 items-center justify-center"
      >
        <Text
          class="font-mono text-[11px] leading-none text-muted-foreground"
          accessibilityLabel={props.label ?? undefined}
        >
          {descriptor().glyph}
        </Text>
      </View>
    );
  }
  return (
    <View
      testID={testID()}
      class="flex w-4 shrink-0 items-center justify-center"
    >
      <PixelIcon
        name={descriptor().icon}
        size={props.size ?? "sm"}
        tone={props.tone ?? "muted"}
        accessibilityLabel={props.label ?? null}
      />
    </View>
  );
}
