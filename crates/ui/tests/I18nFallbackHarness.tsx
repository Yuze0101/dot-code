import { mount, Text, View } from "nsh";
import { t } from "nsh/i18n";

function App() {
  return (
    <View>
      <Text testID="base-fallback">
        {t("settings.language.system", { locale: "zh-TW" })}
      </Text>
      <Text testID="english-fallback">
        {t("settings.language.system", { locale: "fr-FR" })}
      </Text>
    </View>
  );
}

mount(App);
