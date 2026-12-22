import { mount, Text, View } from "nsh";
import { restoreLanguagePreference } from "../src/i18n";
import {
  localizeCredential,
  localizeGuidance,
  localizeHostMessage,
} from "../src/host-messages";

void restoreLanguagePreference();

mount(() => (
  <View>
    <Text testID="host-busy">{localizeHostMessage("session is busy: s1")}</Text>
    <Text testID="host-credential">
      {localizeCredential("saved OPENAI_API_KEY")}
    </Text>
    <Text testID="host-guidance">
      {localizeGuidance(
        "Missing OPENAI_API_KEY. Export OPENAI_API_KEY in your shell or save an API key for openai.",
      ) ?? ""}
    </Text>
    <Text testID="host-approval">
      {localizeHostMessage("Allow this command?")}
    </Text>
    <Text testID="host-trash">
      {localizeHostMessage("Moved session s1 to trash")}
    </Text>
    <Text testID="host-invalid-request">
      {localizeHostMessage("invalid request: bad payload")}
    </Text>
    <Text testID="host-server-closed">
      {localizeHostMessage("server closed the connection")}
    </Text>
    <Text testID="host-passthrough">
      {localizeHostMessage("model authored content stays raw")}
    </Text>
  </View>
));
