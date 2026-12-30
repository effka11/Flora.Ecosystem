import { redirect } from "next/navigation";
import { loginPathWithBuildBust } from "@/lib/build_id";

export default function Home() {
  redirect(loginPathWithBuildBust());
}
