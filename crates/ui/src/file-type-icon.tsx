import { View } from "nsh";
import { FileIcon } from "nsh-glyph";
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
  return (
    <View testID={testID()} class="flex w-4 shrink-0 items-center justify-center">
      <FileIcon
        path={props.path}
        directory={props.directory === true}
        size={props.size ?? "sm"}
        tone={props.tone ?? "muted"}
        accessibilityLabel={props.label ?? undefined}
      />
    </View>
  );
}
