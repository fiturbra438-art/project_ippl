import 'package:flutter/material.dart';
import 'package:provider/provider.dart';
import 'providers/dashboard_provider.dart';
import 'providers/usaha_provider.dart';
import 'providers/transaksi_provider.dart';
import 'providers/portofolio_provider.dart';
import 'providers/forecast_provider.dart';
import 'providers/auth_provider.dart';
import 'providers/produk_provider.dart';
import 'providers/laporan_provider.dart';
import 'providers/chat_ai_provider.dart';
import 'providers/pos_provider.dart';
import 'providers/gudang_provider.dart';
import 'providers/permintaan_stok_provider.dart';
import 'providers/ai_suite_provider.dart';
import 'providers/notifikasi_provider.dart';

import 'models/user_model.dart';
import 'services/token_storage.dart';
import 'screens/manager_dashboard_screen.dart';
import 'screens/dashboard_screen.dart';
import 'screens/login_screen.dart';
import 'screens/usaha_screen.dart';
import 'screens/produk_screen.dart';
import 'screens/transaksi_screen.dart';
import 'screens/laporan_screen.dart';
import 'screens/portofolio_screen.dart';
import 'screens/forecast_screen.dart';
import 'screens/chat_ai_screen.dart';
import 'screens/pos_screen.dart';
import 'screens/gudang_screen.dart';
import 'screens/permintaan_stok_screen.dart';
import 'screens/ai_hub_screen.dart';
import 'screens/user_management_screen.dart';
import 'screens/notifikasi_screen.dart';
import 'theme/app_theme.dart';

void main() {
  runApp(
    ChangeNotifierProvider(
      create: (_) => AuthProvider()..restoreSession(),
      child: Consumer<AuthProvider>(
        builder: (context, auth, _) => KeyedSubtree(
          key: ValueKey<int>(auth.sessionEpoch),
          child: MultiProvider(
            providers: [
              ChangeNotifierProvider(create: (_) => DashboardProvider()),
              ChangeNotifierProvider(create: (_) => UsahaProvider()),
              ChangeNotifierProvider(create: (_) => TransaksiProvider()),
              ChangeNotifierProvider(create: (_) => PortofolioProvider()),
              ChangeNotifierProvider(create: (_) => ForecastProvider()),
              ChangeNotifierProvider(create: (_) => ProdukProvider()),
              ChangeNotifierProvider(create: (_) => LaporanProvider()),
              ChangeNotifierProvider(create: (_) => ChatAiProvider()),
              ChangeNotifierProvider(create: (_) => PosProvider()),
              ChangeNotifierProvider(create: (_) => GudangProvider()),
              ChangeNotifierProvider(create: (_) => PermintaanStokProvider()),
              ChangeNotifierProvider(create: (_) => AiSuiteProvider()),
              ChangeNotifierProvider(create: (_) => NotifikasiProvider()),
            ],
            child: const MultiUsahaApp(),
          ),
        ),
      ),
    ),
  );
}

class MultiUsahaApp extends StatelessWidget {
  const MultiUsahaApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'MultiUsaha - Sistem Manajemen Portofolio Bisnis Terintegrasi AI',
      debugShowCheckedModeBanner: false,
      theme: AppTheme.lightTheme,
      home: const _AppEntryWrapper(),
      routes: {
        '/login': (_) => const LoginScreen(),
        '/pos': (_) => const PosScreen(),
        '/gudang': (_) => const GudangScreen(),
        '/produk': (_) => const ProdukScreen(),
        '/laporan': (_) => const LaporanScreen(),
        '/permintaan-stok': (_) => const PermintaanStokScreen(),
        '/ai-hub': (_) => const AiHubScreen(),
        '/chat': (_) => const ChatAiScreen(),
        '/users': (_) => const UserManagementScreen(),
        '/notifikasi': (_) => const NotifikasiScreen(),
      },
    );
  }
}

class _AppEntryWrapper extends StatelessWidget {
  const _AppEntryWrapper();

  @override
  Widget build(BuildContext context) {
    final auth = context.watch<AuthProvider>();

    if (auth.isRestoring) {
      return const Scaffold(body: Center(child: CircularProgressIndicator()));
    }

    if (!auth.isAuthenticated) {
      return const LoginScreen();
    }

    final role = auth.currentUser?.role ?? UserRole.owner;
    final savedRoute = SessionRouteStorage.read();
    return resolveInitialScreenForRole(role, savedRoute);
  }
}

/// Menentukan layar awal setelah sesi dipulihkan berdasarkan peran & rute terakhir (jika berhak).
Widget resolveInitialScreenForRole(UserRole role, String? savedRoute) {
  switch (savedRoute) {
    case 'usaha':
      if (role == UserRole.owner || role == UserRole.manager || role == UserRole.auditor) {
        return const UsahaScreen();
      }
      break;
    case 'pos':
      if (role == UserRole.owner || role == UserRole.kasir || role == UserRole.manager) {
        return const PosScreen();
      }
      break;
    case 'gudang':
      if (role == UserRole.owner || role == UserRole.adminGudang || role == UserRole.manager) {
        return const GudangScreen();
      }
      break;
    case 'produk':
      if (role == UserRole.owner || role == UserRole.adminGudang || role == UserRole.manager) {
        return const ProdukScreen();
      }
      break;
    case 'permintaan_stok':
      if (role == UserRole.owner || role == UserRole.manager || role == UserRole.adminGudang) {
        return const PermintaanStokScreen();
      }
      break;
    case 'transaksi':
      if (role == UserRole.owner || role == UserRole.kasir || role == UserRole.manager) {
        return const TransaksiScreen();
      }
      break;
    case 'laporan':
      if (role == UserRole.owner || role == UserRole.manager || role == UserRole.auditor) {
        return const LaporanScreen();
      }
      break;
    case 'ai_hub':
      if (role == UserRole.owner) return const AiHubScreen();
      break;
    case 'portofolio':
      if (role == UserRole.owner) return const PortofolioScreen();
      break;
    case 'forecast':
      if (role == UserRole.owner) return const ForecastScreen();
      break;
    case 'chat_ai':
      if (role == UserRole.owner) return const ChatAiScreen();
      break;
    case 'users':
      if (role == UserRole.owner) return const UserManagementScreen();
      break;
  }

  switch (role) {
    case UserRole.manager:
      return const ManagerDashboardScreen();
    case UserRole.kasir:
      return const PosScreen();
    case UserRole.adminGudang:
      return const GudangScreen();
    default:
      return const DashboardScreen();
  }
}
