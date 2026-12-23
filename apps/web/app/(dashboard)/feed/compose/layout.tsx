import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Создать пост");

export default function ComposeLayout({ children }: { children: ReactNode }) {
  return children;
}
