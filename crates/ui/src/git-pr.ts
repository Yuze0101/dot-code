import { openUrl } from "nsh";
import { t } from "nsh/i18n";
import type { AppModel } from "./app-model";
import { parseJson } from "./workspace-state";

export function createPullRequest(model: AppModel, cwd: string) {
  if (!cwd) {
    model.toast(t("header.choose_project_first"), undefined, "danger");
    return;
  }
  if (!model.client.createPr) {
    model.toast(t("header.git_pr_unavailable"), undefined, "danger");
    return;
  }
  model.prompt({
    title: t("header.pr_title_prompt"),
    body: t("header.pr_body_prompt"),
    placeholder: t("header.pr_title_placeholder"),
    confirmLabel: t("header.continue"),
    onConfirm: (value) => {
      const title = value.trim();
      model.confirm({
        title: t("header.pr_confirm_title"),
        body: t("header.pr_confirm_body"),
        confirmLabel: t("header.pr_confirm_label"),
        onConfirm: () => {
          const parsed = parseJson<{
            ok?: boolean;
            url?: string | null;
            created?: boolean;
            error?: string;
          }>(model.client.createPr!(cwd, title, ""), { ok: false });
          model.refresh();
          if (!parsed.ok) {
            model.toast(parsed.error ?? t("header.pr_failed"), undefined, "danger");
            return;
          }
          if (parsed.url) {
            void Promise.resolve(openUrl(parsed.url)).catch(() => {});
          }
          model.toast(parsed.created ? t("header.pr_created") : t("header.pr_opened_page"));
        },
      });
    },
  });
}
