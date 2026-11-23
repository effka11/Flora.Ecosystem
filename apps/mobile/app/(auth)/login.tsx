import { useFloraTheme } from "@/lib/flora_theme_provider";
import { AuthFlow, type AuthFlowMode } from "@/components/auth/auth_flow";
import { useLocalSearchParams } from "expo-router";

export default function LoginScreen() {
  useFloraTheme();
  const { panel } = useLocalSearchParams<{ panel?: string }>();
  const initialMode: AuthFlowMode = panel === "register" ? "register" : "login";
  return <AuthFlow initialMode={initialMode} />;
}
