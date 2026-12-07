import 'package:flutter/material.dart';
import 'package:provider/provider.dart';
import '../models/user_model.dart';
import '../providers/auth_provider.dart';
import '../providers/permintaan_stok_provider.dart';
import '../services/token_storage.dart';
import '../screens/ai_hub_screen.dart';
import '../screens/chat_ai_screen.dart';
import '../screens/dashboard_screen.dart';
import '../screens/forecast_screen.dart';
import '../screens/gudang_screen.dart';
import '../screens/laporan_screen.dart';
import '../screens/login_screen.dart';
import '../screens/manager_dashboard_screen.dart';
import '../screens/permintaan_stok_screen.dart';
import '../screens/portofolio_screen.dart';
import '../screens/pos_screen.dart';
import '../screens/produk_screen.dart';
import '../screens/transaksi_screen.dart';
import '../screens/usaha_screen.dart';
import '../screens/user_management_screen.dart';
import '../theme/app_theme.dart';

/// Drawer navigasi terpadu untuk Android & tablet potret dengan RBAC lengkap dan tombol Logout.
class AppMobileDrawer extends StatelessWidget {
  final String activeRoute;

  const AppMobileDrawer({super.key, required this.activeRoute});

  /// Menampilkan dialog konfirmasi lalu mengeluarkan sesi pengguna secara aman.
  static Future<void> confirmLogout(BuildContext context) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Row(
          children: [
            Icon(Icons.logout_rounded, color: Color(0xFFDC2626)),
            SizedBox(width: 8),
            Expanded(child: Text('Keluar dari Akun?')),
          ],
        ),
        content: const Text(
          'Anda akan keluar dari sesi saat ini dan kembali ke halaman login.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('Batal'),
          ),
          ElevatedButton(
            style: ElevatedButton.styleFrom(
              backgroundColor: const Color(0xFFDC2626),
              foregroundColor: Colors.white,
            ),
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('Keluar'),
          ),
        ],
      ),
    );
    if (confirmed != true || !context.mounted) return;
    context.read<AuthProvider>().logout();
    Navigator.of(context).pushAndRemoveUntil(
      MaterialPageRoute(builder: (_) => const LoginScreen()),
      (_) => false,
    );
  }

  void _openRoute(BuildContext context, String route, Widget screen) {
    Navigator.pop(context);
    if (activeRoute == route) return;
    SessionRouteStorage.save(route);
    Navigator.pushReplacement(
      context,
      MaterialPageRoute(builder: (_) => screen),
    );
  }

  @override
  Widget build(BuildContext context) {
    final auth = context.watch<AuthProvider>();
    final user = auth.currentUser;
    final role = user?.role ?? UserRole.owner;
    final pendingRestock = Provider.of<PermintaanStokProvider?>(context)?.pendingCount ?? 0;

    return Drawer(
      child: SafeArea(
        child: Column(
          children: [
            Container(
              width: double.infinity,
              padding: const EdgeInsets.fromLTRB(20, 20, 20, 18),
              decoration: const BoxDecoration(color: AppTheme.primaryBlue),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  const Row(
                    children: [
                      Icon(Icons.auto_graph_rounded, color: Colors.white, size: 22),
                      SizedBox(width: 10),
                      Text(
                        'MultiUsaha',
                        style: TextStyle(color: Colors.white, fontSize: 20, fontWeight: FontWeight.bold),
                      ),
                    ],
                  ),
                  const SizedBox(height: 10),
                  Text(
                    user?.nama ?? 'Pengguna',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(color: Colors.white, fontSize: 14, fontWeight: FontWeight.w600),
                  ),
                  const SizedBox(height: 2),
                  Text(
                    '${role.label}${user?.email.isNotEmpty == true ? ' • ${user!.email}' : ''}',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(color: Colors.white70, fontSize: 12),
                  ),
                ],
              ),
            ),
            Expanded(
              child: ListView(
                padding: const EdgeInsets.symmetric(vertical: 8),
                children: [
                  if (role == UserRole.owner || role == UserRole.auditor)
                    _buildTile(
                      context,
                      route: 'dashboard',
                      icon: Icons.dashboard_rounded,
                      label: 'Dashboard',
                      onTap: () => _openRoute(context, 'dashboard', const DashboardScreen()),
                    )
                  else if (role == UserRole.manager)
                    _buildTile(
                      context,
                      route: 'dashboard',
                      icon: Icons.storefront_rounded,
                      label: 'Operasional Cabang',
                      onTap: () => _openRoute(context, 'dashboard', const ManagerDashboardScreen()),
                    ),
                  if (role == UserRole.owner || role == UserRole.manager || role == UserRole.auditor)
                    _buildTile(
                      context,
                      route: 'usaha',
                      icon: Icons.store_mall_directory_rounded,
                      label: 'Unit Usaha',
                      onTap: () => _openRoute(context, 'usaha', const UsahaScreen()),
                    ),
                  if (role == UserRole.owner || role == UserRole.kasir || role == UserRole.manager)
                    _buildTile(
                      context,
                      route: 'pos',
                      icon: Icons.point_of_sale_rounded,
                      label: 'Kasir POS',
                      onTap: () => _openRoute(context, 'pos', const PosScreen()),
                    ),
                  if (role == UserRole.owner || role == UserRole.adminGudang || role == UserRole.manager)
                    _buildTile(
                      context,
                      route: 'gudang',
                      icon: Icons.warehouse_rounded,
                      label: 'Gudang & Transfer',
                      onTap: () => _openRoute(context, 'gudang', const GudangScreen()),
                    ),
                  if (role == UserRole.owner || role == UserRole.adminGudang || role == UserRole.manager)
                    _buildTile(
                      context,
                      route: 'produk',
                      icon: Icons.inventory_2_rounded,
                      label: 'Katalog Produk',
                      onTap: () => _openRoute(context, 'produk', const ProdukScreen()),
                    ),
                  if (role == UserRole.owner || role == UserRole.manager || role == UserRole.adminGudang)
                    _buildTile(
                      context,
                      route: 'permintaan_stok',
                      icon: Icons.add_shopping_cart_rounded,
                      label: 'Permintaan Stok',
                      badgeCount: pendingRestock,
                      onTap: () => _openRoute(context, 'permintaan_stok', const PermintaanStokScreen()),
                    ),
                  if (role == UserRole.owner || role == UserRole.kasir || role == UserRole.manager)
                    _buildTile(
                      context,
                      route: 'transaksi',
                      icon: Icons.receipt_long_rounded,
                      label: 'Transaksi Kas',
                      onTap: () => _openRoute(context, 'transaksi', const TransaksiScreen()),
                    ),
                  if (role == UserRole.owner || role == UserRole.manager || role == UserRole.auditor)
                    _buildTile(
                      context,
                      route: 'laporan',
                      icon: Icons.assessment_rounded,
                      label: 'Laporan Keuangan',
                      onTap: () => _openRoute(context, 'laporan', const LaporanScreen()),
                    ),
                  if (role == UserRole.owner) ...[
                    const Divider(height: 16),
                    _buildTile(
                      context,
                      route: 'ai_hub',
                      icon: Icons.auto_awesome_rounded,
                      label: 'AI Suite (Owner)',
                      onTap: () => _openRoute(context, 'ai_hub', const AiHubScreen()),
                    ),
                    _buildTile(
                      context,
                      route: 'portofolio',
                      icon: Icons.pie_chart_rounded,
                      label: 'Portofolio BCG',
                      onTap: () => _openRoute(context, 'portofolio', const PortofolioScreen()),
                    ),
                    _buildTile(
                      context,
                      route: 'forecast',
                      icon: Icons.trending_up_rounded,
                      label: 'Prediksi AI',
                      onTap: () => _openRoute(context, 'forecast', const ForecastScreen()),
                    ),
                    _buildTile(
                      context,
                      route: 'chat_ai',
                      icon: Icons.smart_toy_rounded,
                      label: 'Chatbot BI AI',
                      onTap: () => _openRoute(context, 'chat_ai', const ChatAiScreen()),
                    ),
                    _buildTile(
                      context,
                      route: 'users',
                      icon: Icons.manage_accounts_rounded,
                      label: 'Kelola Pengguna & Audit',
                      onTap: () => _openRoute(context, 'users', const UserManagementScreen()),
                    ),
                  ],
                ],
              ),
            ),
            const Divider(height: 1),
            ListTile(
              leading: const Icon(Icons.logout_rounded, color: Color(0xFFDC2626)),
              title: const Text(
                'Keluar / Logout',
                style: TextStyle(color: Color(0xFFDC2626), fontWeight: FontWeight.w600),
              ),
              onTap: () {
                Navigator.pop(context);
                AppMobileDrawer.confirmLogout(context);
              },
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildTile(
    BuildContext context, {
    required String route,
    required IconData icon,
    required String label,
    required VoidCallback onTap,
    int badgeCount = 0,
  }) {
    final isSelected = activeRoute == route;
    return ListTile(
      selected: isSelected,
      selectedTileColor: AppTheme.lightBlueBg,
      leading: Icon(icon, color: isSelected ? AppTheme.primaryBlue : AppTheme.textSecondary, size: 20),
      title: Text(
        label,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(
          color: isSelected ? AppTheme.primaryBlue : AppTheme.textPrimary,
          fontWeight: isSelected ? FontWeight.bold : FontWeight.w500,
          fontSize: 14,
        ),
      ),
      trailing: badgeCount > 0
          ? Container(
              padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
              decoration: BoxDecoration(
                color: const Color(0xFFDC2626),
                borderRadius: BorderRadius.circular(10),
              ),
              child: Text(
                '$badgeCount',
                style: const TextStyle(color: Colors.white, fontSize: 11, fontWeight: FontWeight.bold),
              ),
            )
          : null,
      onTap: onTap,
    );
  }
}
