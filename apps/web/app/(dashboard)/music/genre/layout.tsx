import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Жанр");

export default function MusicGenreSectionLayout({ children }: { children: ReactNode }) {
  return children;
}
