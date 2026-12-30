import { Link, Stack } from 'expo-router';
import { StyleSheet } from 'react-native';

import { Text, View } from '@/components/themed';
import { liveGridStyles } from '@/lib/live_grid_styles';
import { floraSpacing, kegl, sPx } from '@/lib/theme';

export default function NotFoundScreen() {
  return (
    <>
      <Stack.Screen options={{ title: 'Oops!' }} />
      <View style={styles.container}>
        <Text style={styles.title}>{"This screen doesn't exist."}</Text>

        <Link href="/" style={styles.link}>
          <Text style={styles.linkText}>Go to home screen!</Text>
        </Link>
      </View>
    </>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  container: {
    flex: 1,
    alignItems: 'center',
    justifyContent: 'center',
    padding: sPx(20),
  },
  title: {
    fontSize: kegl(20),
    fontWeight: 'bold',
  },
  link: {
    marginTop: floraSpacing.grid,
    paddingVertical: floraSpacing.grid,
  },
  linkText: {
    fontSize: kegl(14),
    color: '#2e78b7',
  },
}));
