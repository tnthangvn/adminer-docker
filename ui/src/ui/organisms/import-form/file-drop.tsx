import { useTranslation } from "react-i18next";
import { FileDrop as AnyFileDrop } from "@/ui/organisms/file-drop";
import { ACCEPTED_FILES, formatOf } from "@/ui/organisms/import-form/import-file";

type FileDropProps = { file: File | null; disabled: boolean; onFile: (file: File | null) => void };

export function FileDrop(props: FileDropProps) {
  const { t } = useTranslation();
  return (
    <AnyFileDrop
      label={t("transfer.import.file")}
      about={t("transfer.import.accepted")}
      accept={ACCEPTED_FILES}
      problemOf={({ name }) => (formatOf(name) ? null : t("transfer.import.unsupported", { name }))}
      {...props}
    />
  );
}
