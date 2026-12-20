import { linkedSignal, Text, View } from "nsh";
import {
  Input,
  NoticeBanner,
  QuestionForm,
  type QuestionAnswer,
  type QuestionItem,
  type QuestionKind,
} from "nsh-glyph";
import { read, type Readable } from "./shared";

const OTHER_ID = "__dotcode_other__";

export type QuestionPromptKind =
  | "single_select"
  | "multi_select"
  | "boolean"
  | "text";

export interface QuestionCardOption {
  id: string;
  label: string;
  description?: string | null;
  disabled?: boolean;
  disabledReason?: string | null;
}

export interface QuestionCardPrompt {
  id: string;
  kind: QuestionPromptKind;
  prompt: string;
  description?: string | null;
  required?: boolean;
  options?: QuestionCardOption[];
  allowOther?: boolean;
  otherLabel?: string | null;
  minSelections?: number | null;
  maxSelections?: number | null;
  placeholder?: string | null;
}

export interface QuestionCardRequest {
  id: string;
  title: string;
  description?: string | null;
  questions: QuestionCardPrompt[];
  allowSkip?: boolean;
  submitLabel?: string | null;
  expiresAt?: string | null;
}

export interface QuestionCardAnswer {
  questionId: string;
  selected: string[];
  text: string | null;
  boolean: boolean | null;
  other: string | null;
  skipped: boolean;
}

export interface QuestionCardResponse {
  outcome: "answered" | "skipped" | "cancelled";
  answers: QuestionCardAnswer[];
}

export interface QuestionCardView {
  request: QuestionCardRequest;
  response?: QuestionCardResponse | null;
}

export interface QuestionCardProps {
  question: Readable<QuestionCardView>;
  submitting?: Readable<boolean>;
  disabled?: Readable<boolean>;
  invalidReason?: Readable<string | null>;
  onSubmit?: (response: QuestionCardResponse) => void;
  onSkip?: (response: QuestionCardResponse) => void;
  onCancel?: (response: QuestionCardResponse) => void;
}

function toQuestionKind(kind: QuestionPromptKind): QuestionKind {
  switch (kind) {
    case "single_select":
      return "single";
    case "multi_select":
      return "multiple";
    case "boolean":
      return "yesNo";
    case "text":
      return "text";
  }
}

function toFormQuestions(questions: QuestionCardPrompt[]): QuestionItem[] {
  return questions.map((prompt) => {
    const options = (prompt.options ?? [])
      .filter((option) => !option.disabled)
      .map((option) => ({
        id: option.id,
        label: option.label,
        description: option.description ?? null,
      }));
    if (prompt.allowOther) {
      options.push({
        id: OTHER_ID,
        label: prompt.otherLabel ?? "Other",
        description: null,
      });
    }
    return {
      id: prompt.id,
      title: prompt.prompt,
      description: prompt.description ?? null,
      kind: toQuestionKind(prompt.kind),
      options: prompt.kind === "boolean" ? [] : options,
      required: prompt.required ?? true,
      placeholder: prompt.placeholder ?? null,
    };
  });
}

export function QuestionCard(props: QuestionCardProps) {
  const view = () => read(props.question);
  const request = () => view().request;
  const response = () => view().response ?? null;
  const submitting = () => read(props.submitting ?? false);
  const disabled = () => read(props.disabled ?? false);
  const requestId = () => request().id;

  const answers = linkedSignal<QuestionAnswer[]>(() => {
    requestId();
    return [];
  });
  const step = linkedSignal<number>(() => {
    requestId();
    return 0;
  });
  const otherText = linkedSignal<Record<string, string>>(() => {
    requestId();
    return {};
  });
  const localInvalid = linkedSignal<string | null>(() => {
    requestId();
    return null;
  });

  const questions = () => request().questions;
  const currentIndex = () =>
    Math.max(0, Math.min(questions().length - 1, step()));
  const currentPrompt = () => questions()[currentIndex()] ?? null;
  const expiredByTime = () => {
    const value = request().expiresAt;
    if (!value) {
      return false;
    }
    const timestamp = Date.parse(value);
    return Number.isFinite(timestamp) && timestamp <= Date.now();
  };
  const blocked = () => disabled() || expiredByTime() || response() !== null;

  const answerFor = (prompt: QuestionCardPrompt): QuestionAnswer | undefined =>
    answers().find((answer) => answer.questionId === prompt.id);

  const otherSelected = () => {
    const prompt = currentPrompt();
    if (!prompt || !prompt.allowOther) {
      return false;
    }
    return (answerFor(prompt)?.values ?? []).includes(OTHER_ID);
  };

  const disabledOptions = () => {
    const prompt = currentPrompt();
    if (!prompt) {
      return [];
    }
    return (prompt.options ?? []).filter((option) => option.disabled);
  };

  const mapAnswer = (
    prompt: QuestionCardPrompt,
    raw: QuestionAnswer | undefined,
    others: Record<string, string>,
  ): QuestionCardAnswer => {
    const values = raw?.values ?? [];
    const pickedOther = prompt.allowOther && values.includes(OTHER_ID);
    const cleaned = values.filter((value) => value !== OTHER_ID);
    const other = pickedOther ? (others[prompt.id] ?? "").trim() || null : null;
    switch (prompt.kind) {
      case "boolean": {
        const boolean = cleaned.includes("yes")
          ? true
          : cleaned.includes("no")
            ? false
            : null;
        return {
          questionId: prompt.id,
          selected: [],
          text: null,
          boolean,
          other: null,
          skipped: false,
        };
      }
      case "text":
        return {
          questionId: prompt.id,
          selected: [],
          text: (raw?.text ?? "").trim() || null,
          boolean: null,
          other: null,
          skipped: false,
        };
      case "single_select":
      case "multi_select":
        return {
          questionId: prompt.id,
          selected: cleaned,
          text: null,
          boolean: null,
          other,
          skipped: false,
        };
    }
  };

  const validateAnswer = (
    prompt: QuestionCardPrompt,
    answer: QuestionCardAnswer,
    tappedOther: boolean,
  ): string | null => {
    const required = prompt.required ?? true;
    if (prompt.kind === "text") {
      if (!answer.text) {
        return required ? `Answer ${prompt.prompt}` : null;
      }
      return null;
    }
    if (prompt.kind === "boolean") {
      if (answer.boolean === null) {
        return required ? `Answer ${prompt.prompt}` : null;
      }
      return null;
    }
    const count = answer.selected.length + (answer.other ? 1 : 0);
    if (tappedOther && !answer.other) {
      return `Enter a value for ${prompt.otherLabel ?? "Other"}.`;
    }
    if (count === 0) {
      return required ? `Answer ${prompt.prompt}` : null;
    }
    if (prompt.kind === "single_select" && count !== 1) {
      return `Choose one option for ${prompt.prompt}.`;
    }
    if (prompt.kind === "multi_select") {
      const minimum = prompt.minSelections ?? 1;
      if (count < minimum) {
        return `Choose at least ${minimum} option${minimum === 1 ? "" : "s"} for ${prompt.prompt}.`;
      }
      if (prompt.maxSelections !== null && prompt.maxSelections !== undefined) {
        if (count > prompt.maxSelections) {
          return `Choose at most ${prompt.maxSelections} option${prompt.maxSelections === 1 ? "" : "s"} for ${prompt.prompt}.`;
        }
      }
    }
    return null;
  };

  const collect = (
    source: QuestionAnswer[],
    others: Record<string, string>,
  ): { response: QuestionCardResponse; error: string | null } => {
    const mapped: QuestionCardAnswer[] = [];
    for (const prompt of questions()) {
      const raw = source.find((answer) => answer.questionId === prompt.id);
      const touched =
        raw !== undefined &&
        ((raw.values ?? []).length > 0 ||
          (raw.text ?? "").trim().length > 0 ||
          Object.prototype.hasOwnProperty.call(others, prompt.id));
      if (!touched) {
        if (prompt.required ?? true) {
          return {
            response: { outcome: "answered", answers: [] },
            error: `Answer ${prompt.prompt}`,
          };
        }
        continue;
      }
      const tappedOther = (raw?.values ?? []).includes(OTHER_ID);
      const answer = mapAnswer(prompt, raw, others);
      const error = validateAnswer(prompt, answer, tappedOther);
      if (error) {
        return {
          response: { outcome: "answered", answers: [] },
          error,
        };
      }
      mapped.push(answer);
    }
    return {
      response: { outcome: "answered", answers: mapped },
      error: null,
    };
  };

  const submit = (payload: { answers: QuestionAnswer[] }) => {
    answers.set(payload.answers);
    const collected = collect(payload.answers, otherText());
    if (collected.error) {
      localInvalid.set(collected.error);
      return;
    }
    localInvalid.set(null);
    props.onSubmit?.(collected.response);
  };

  const statusLabel = () => {
    const responseNow = response();
    if (!responseNow) {
      return "";
    }
    switch (responseNow.outcome) {
      case "answered":
        return "Answered";
      case "skipped":
        return "Skipped";
      case "cancelled":
        return "Cancelled";
    }
  };

  const statusTone = () => {
    const outcome = response()?.outcome;
    if (outcome === "answered") {
      return { mark: "[OK]", color: "text-primary", border: "border-l-primary" };
    }
    if (outcome === "skipped") {
      return { mark: "[~]", color: "text-muted-foreground", border: "border-l-border" };
    }
    return { mark: "[!]", color: "text-destructive", border: "border-l-destructive" };
  };

  const invalid = () => read(props.invalidReason ?? null) ?? localInvalid();

  return (
    <View testID="question-card" class="flex w-full min-w-0 flex-col gap-2">
      <If when={response() !== null}>
        <View
          class={`flex w-full min-w-0 flex-row flex-wrap items-center gap-2 border-l-2 bg-card px-3 py-2 ${statusTone().border}`}
        >
          <Text class={`font-mono text-[11px] font-bold ${statusTone().color}`}>
            {statusTone().mark}
          </Text>
          <Text class="font-mono text-[11px] font-bold text-foreground">
            {statusLabel()}
          </Text>
          <Text class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">
            {request().title}
          </Text>
          <If when={response()?.outcome === "answered"}>
            <Text class="shrink-0 font-mono text-[11px] text-muted-foreground">
              {`${response()?.answers.length ?? 0} ${response()?.answers.length === 1 ? "answer" : "answers"}`}
            </Text>
          </If>
        </View>
      </If>

      <If when={response() === null && expiredByTime()}>
        <NoticeBanner
          tone="warning"
          title="QUESTION EXPIRED"
          body="The question window closed; no answer was sent."
        />
      </If>

      <If when={response() === null}>
        <QuestionForm
          questions={toFormQuestions(questions())}
          value={answers()}
          step={currentIndex()}
          submitting={submitting()}
          disabled={blocked()}
          invalidReason={invalid()}
          showProgress={true}
          allowSkip={request().allowSkip ?? false}
          allowCancel={true}
          submitLabel={request().submitLabel ?? "Submit"}
          skipLabel="Skip"
          cancelLabel="Cancel"
          accessibilityLabel={`${request().title}. ${questions().length} question${
            questions().length === 1 ? "" : "s"
          }.`}
          onChange={(event) => {
            answers.set(event.answers);
            localInvalid.set(null);
          }}
          onStepChange={(event) => {
            step.set(event.step);
            localInvalid.set(null);
          }}
          onSubmit={submit}
          onSkip={() => {
            localInvalid.set(null);
            props.onSkip?.({ outcome: "skipped", answers: [] });
          }}
          onCancel={() => {
            localInvalid.set(null);
            props.onCancel?.({ outcome: "cancelled", answers: [] });
          }}
        />

        <If when={currentPrompt() !== null && otherSelected()}>
          <View class="flex w-full min-w-0 flex-col gap-1 px-3 pb-2">
            <Text class="font-mono text-[11px] font-bold text-muted-foreground">
              {`:: ${currentPrompt()?.otherLabel ?? "Other"}`}
            </Text>
            <Input
              testID="question-other"
              value={otherText()[currentPrompt()?.id ?? ""] ?? ""}
              placeholder={
                currentPrompt()?.placeholder ??
                `Enter ${currentPrompt()?.otherLabel ?? "other"} answer`
              }
              accessibilityLabel={`${currentPrompt()?.otherLabel ?? "Other"} answer`}
              autoCorrect={false}
              autoCapitalize="none"
              disabled={blocked()}
              onChange={(event) => {
                const id = currentPrompt()?.id ?? "";
                otherText.update((current) => ({
                  ...current,
                  [id]: event.value,
                }));
                localInvalid.set(null);
              }}
            />
          </View>
        </If>

        <If when={disabledOptions().length > 0}>
          <View class="flex w-full min-w-0 flex-col gap-0.5 px-3 pb-2">
            {disabledOptions().map((option) => (
              <Text class="font-mono text-[11px] text-muted-foreground">
                {`[!] ${option.label} unavailable · ${option.disabledReason ?? "disabled"}`}
              </Text>
            ))}
          </View>
        </If>

        <If when={questions().length === 0}>
          <Text class="font-mono text-[11px] text-muted-foreground">
            No questions to answer.
          </Text>
        </If>
      </If>
    </View>
  );
}
