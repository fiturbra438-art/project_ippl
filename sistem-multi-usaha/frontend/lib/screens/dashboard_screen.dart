import 'package:flutter/material.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/user_model.dart';
import '../providers/auth_provider.dart';
import '../providers/usaha_provider.dart';
import '../providers/notifikasi_provider.dart';
import '../providers/permintaan_stok_provider.dart';
import '../theme/app_theme.dart';
import '../widgets/responsive_layout.dart';
import '../widgets/app_sidebar.dart';
import '../widgets/app_navigator.dart';
import 'usaha_screen.dart';
import 'pos_screen.dart';
import 'gudang_screen.dart';
import 'permintaan_stok_screen.dart';
import 'ai_hub_screen.dart';
import 'chat_ai_screen.dart';
import 'user_management_screen.dart';
import 'notifikasi_screen.dart';
import 'manager_dashboard_screen.dart';
import 'login_screen.dart';

class DashboardScreen extends StatefulWidget {
  const DashboardScreen({super.key});

  @override
  State<DashboardScreen> createState() => _DashboardScreenState();
}

class _DashboardScreenState extends State<DashboardScreen> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final auth = context.read<AuthProvider>();
      final role = auth.currentUser?.role;
      if (auth.isAuthenticated && role == UserRole.owner) {
        Provider.of<NotifikasiProvider?>(context, listen: false)?.fetchNotifikasiFromApi();
        Provider.of<PermintaanStokProvider?>(context, listen: false)?.fetchPermintaanFromApi();
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final auth = context.watch<AuthProvider>();

    // 1. Guard Autentikasi: Jika belum login, arahkan ke LoginScreen
    if (!auth.isAuthenticated) {
      return const LoginScreen();
    }

    // 2. Guard Peran (Role Isolation): Jika manajer, kasir, atau admin gudang mencoba membuka DashboardScreen,
    // langsung alihkan ke layar operasional yang sesuai secara otomatis.
    final role = auth.currentUser?.role ?? UserRole.owner;
    if (role == UserRole.manager) {
      return const ManagerDashboardScreen();
    } else if (role == UserRole.kasir) {
      return const PosScreen();
    } else if (role == UserRole.adminGudang) {
      return const GudangScreen();
    }

    final isMobile = ResponsiveLayout.isMobile(context);
    final notif = context.watch<NotifikasiProvider>();

    return Scaffold(
      appBar: isMobile
          ? AppBar(
              backgroundColor: AppTheme.surfaceWhite,
              elevation: 0,
              centerTitle: false,
              title: Text(
                'MultiUsaha (${auth.currentUser?.role.label ?? "Owner"})',
                style: const TextStyle(color: AppTheme.primaryBlue, fontWeight: FontWeight.bold, fontSize: 18),
              ),
              actions: [
                Stack(
                  alignment: Alignment.topRight,
                  children: [
                    IconButton(
                      icon: const Icon(Icons.notifications_none_rounded, color: AppTheme.textPrimary),
                      onPressed: () => AppNavigator.pushFullscreen(context, const NotifikasiScreen()),
                    ),
                    if (notif.unreadCount > 0)
                      Container(
                        margin: const EdgeInsets.only(top: 8, right: 8),
                        padding: const EdgeInsets.all(4),
                        decoration: const BoxDecoration(color: Color(0xFFDC2626), shape: BoxShape.circle),
                        child: Text('${notif.unreadCount}', style: const TextStyle(fontSize: 10, color: Colors.white, fontWeight: FontWeight.bold)),
                      ),
                  ],
                ),
              ],
            )
          : null,
      drawer: isMobile ? _buildNavigationDrawer(context) : null,
      body: Row(
        children: [
          if (!isMobile) const AppSidebar(activeRoute: 'dashboard'),
          Expanded(
            child: SafeArea(
              child: SingleChildScrollView(
                padding: EdgeInsets.symmetric(horizontal: isMobile ? 16 : 32, vertical: 24),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (!isMobile) _buildDesktopTopBar(context),
                    if (!isMobile) const SizedBox(height: 24),
                    _buildQuickActionCards(context),
                    const SizedBox(height: 24),
                    _buildOverviewCards(context),
                    const SizedBox(height: 32),
                    _buildBusinessUnitsSection(context),
                    const SizedBox(height: 32),
                    _buildAllocationRecommendationCard(context),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
      bottomNavigationBar: isMobile ? _buildMobileBottomBar(context) : null,
    );
  }

  Widget _buildDesktopTopBar(BuildContext context) {
    final auth = context.watch<AuthProvider>();
    final notif = context.watch<NotifikasiProvider>();

    final isOwner = auth.isOwner;

    return Row(
      mainAxisAlignment: MainAxisAlignment.spaceBetween,
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Text(
                  'Dashboard ${auth.currentUser?.role.label ?? "Owner"}',
                  style: const TextStyle(fontSize: 24, fontWeight: FontWeight.w800, color: AppTheme.textPrimary),
                ),
                const SizedBox(width: 12),
                _buildRoleTag(auth.currentUser?.role ?? UserRole.owner),
              ],
            ),
            const SizedBox(height: 4),
            Text(
              isOwner
                  ? 'Pantau performa finansial, stok, POS, dan intelijen AI seluruh unit usaha.'
                  : 'Akses operasional terbatas sesuai penempatan unit kerja oleh Owner.',
              style: const TextStyle(fontSize: 14, color: AppTheme.textSecondary),
            ),
          ],
        ),
        Row(
          children: [
            // Unit Selector
            Builder(
              builder: (context) {
                final accessible = context
                    .watch<UsahaProvider>()
                    .getDaftarUsahaForUser(auth.currentUser?.unitAksesIds ?? const [], isOwner);
                final allowedValues = <int?>[
                  if (isOwner) null,
                  ...accessible.map((u) => u.id),
                ];
                final safeSelected = allowedValues.contains(auth.selectedUnitId)
                    ? auth.selectedUnitId
                    : (allowedValues.isNotEmpty ? allowedValues.first : null);
                return Container(
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  decoration: BoxDecoration(color: AppTheme.surfaceWhite, borderRadius: BorderRadius.circular(10), border: Border.all(color: AppTheme.cardBorder)),
                  child: DropdownButtonHideUnderline(
                    child: DropdownButton<int?>(
                      value: allowedValues.contains(safeSelected) ? safeSelected : null,
                      hint: const Text('Pilih Unit'),
                      items: [
                        if (isOwner)
                          const DropdownMenuItem<int?>(value: null, child: Text('🏢 Konsolidasi Semua Unit')),
                        ...accessible.map((u) {
                          return DropdownMenuItem<int?>(value: u.id, child: Text('📍 ${u.nama}'));
                        }),
                      ],
                      onChanged: (val) => auth.setSelectedUnit(val),
                    ),
                  ),
                );
              },
            ),
            const SizedBox(width: 12),
            Stack(
              alignment: Alignment.topRight,
              children: [
                IconButton.filledTonal(
                  icon: const Icon(Icons.notifications_none_rounded, color: AppTheme.primaryBlue),
                  onPressed: () => AppNavigator.pushFullscreen(context, const NotifikasiScreen()),
                ),
                if (notif.unreadCount > 0)
                  Container(
                    margin: const EdgeInsets.only(top: 4, right: 4),
                    padding: const EdgeInsets.all(4),
                    decoration: const BoxDecoration(color: Color(0xFFDC2626), shape: BoxShape.circle),
                    child: Text('${notif.unreadCount}', style: const TextStyle(fontSize: 10, color: Colors.white, fontWeight: FontWeight.bold)),
                  ),
              ],
            ),
          ],
        ),
      ],
    );
  }

  Widget _buildRoleTag(UserRole role) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
      decoration: BoxDecoration(color: AppTheme.lightGreenBg, borderRadius: BorderRadius.circular(6)),
      child: Text(
        'Hak Akses: ${role.label}',
        style: const TextStyle(fontSize: 11, fontWeight: FontWeight.bold, color: AppTheme.accentGreen),
      ),
    );
  }

  // Quick Action Shortcut Tiles
  Widget _buildQuickActionCards(BuildContext context) {
    final auth = context.watch<AuthProvider>();
    final role = auth.currentUser?.role ?? UserRole.owner;

    return Wrap(
      spacing: 12,
      runSpacing: 12,
      children: [
        if (role == UserRole.owner || role == UserRole.kasir)
          _buildActionChip(context, Icons.point_of_sale_rounded, 'Buka Mesin Kasir (POS)', () {
            AppNavigator.pushFullscreen(context, const PosScreen());
          }),
        if (role == UserRole.owner || role == UserRole.adminGudang)
          _buildActionChip(context, Icons.warehouse_rounded, 'Transfer & Opname Gudang', () {
            AppNavigator.pushFullscreen(context, const GudangScreen());
          }),
        if (role == UserRole.owner || role == UserRole.manager || role == UserRole.adminGudang)
          Builder(
            builder: (ctx) {
              final pending = Provider.of<PermintaanStokProvider?>(ctx)?.pendingCount ?? 0;
              final label = pending > 0 ? 'Permintaan Stok ($pending)' : 'Permintaan Stok';
              return _buildActionChip(context, Icons.add_shopping_cart_rounded, label, () {
                AppNavigator.pushFullscreen(context, const PermintaanStokScreen());
              });
            },
          ),
        if (role == UserRole.owner)
          _buildActionChip(context, Icons.auto_awesome_rounded, 'AI Intelligence Suite', () {
            AppNavigator.pushFullscreen(context, const AiHubScreen());
          }),
        if (role == UserRole.owner || role == UserRole.auditor)
          _buildActionChip(context, Icons.manage_accounts_rounded, 'Kelola Pengguna & Audit', () {
            AppNavigator.pushFullscreen(context, const UserManagementScreen());
          }),
      ],
    );
  }

  Widget _buildActionChip(BuildContext context, IconData icon, String label, VoidCallback onTap) {
    return ActionChip(
      avatar: Icon(icon, size: 16, color: AppTheme.primaryBlue),
      label: Text(label, style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 12, color: AppTheme.textPrimary)),
      backgroundColor: AppTheme.surfaceWhite,
      side: const BorderSide(color: AppTheme.cardBorder),
      onPressed: onTap,
    );
  }

  // Finansial Metrics
  Widget _buildOverviewCards(BuildContext context) {
    final auth = context.watch<AuthProvider>();
    final usahaProv = context.watch<UsahaProvider>();
    final currency = NumberFormat.currency(locale: 'id_ID', symbol: 'Rp ', decimalDigits: 0);

    // Karyawan hanya melihat kalkulasi unit yang diizinkan untuknya
    final unitList = usahaProv.getDaftarUsahaForUser(auth.currentUser?.unitAksesIds ?? [], auth.isOwner);

    final totalPendapatan = unitList.fold(0.0, (sum, u) => sum + u.pendapatanBulanIni);
    final totalPengeluaran = unitList.fold(0.0, (sum, u) => sum + u.pengeluaranBulanIni);
    final totalLabaBersih = totalPendapatan - totalPengeluaran;
    final marginPersen = totalPendapatan > 0 ? ((totalLabaBersih / totalPendapatan) * 100.0).toStringAsFixed(1) : '0';

    return LayoutBuilder(
      builder: (context, constraints) {
        final isNarrow = constraints.maxWidth < 650;
        final cardWidth = isNarrow ? constraints.maxWidth : (constraints.maxWidth - 32) / 3;

        return Wrap(
          spacing: 16,
          runSpacing: 16,
          children: [
            _buildStatCard(
              title: auth.isOwner ? 'Total Omzet Terkonsolidasi' : 'Pendapatan Unit Ditugaskan',
              value: currency.format(totalPendapatan),
              badgeText: '${unitList.length} Unit Aktif',
              isBadgePositive: true,
              icon: Icons.trending_up_rounded,
              iconColor: AppTheme.primaryBlue,
              iconBg: AppTheme.lightBlueBg,
              width: cardWidth,
            ),
            _buildStatCard(
              title: 'Total Arus Kas Keluar',
              value: currency.format(totalPengeluaran),
              badgeText: 'Operasional',
              isBadgePositive: true,
              icon: Icons.account_balance_wallet_outlined,
              iconColor: AppTheme.textSecondary,
              iconBg: const Color(0xFFF1F5F9),
              width: cardWidth,
            ),
            _buildStatCard(
              title: 'Laba Bersih Operasional',
              value: currency.format(totalLabaBersih),
              badgeText: '$marginPersen% Margin',
              isBadgePositive: totalLabaBersih >= 0,
              icon: Icons.monetization_on_outlined,
              iconColor: AppTheme.accentGreen,
              iconBg: AppTheme.lightGreenBg,
              width: cardWidth,
            ),
          ],
        );
      },
    );
  }

  Widget _buildStatCard({
    required String title,
    required String value,
    required String badgeText,
    required bool isBadgePositive,
    required IconData icon,
    required Color iconColor,
    required Color iconBg,
    required double width,
  }) {
    return Container(
      width: width,
      padding: const EdgeInsets.all(20),
      decoration: BoxDecoration(
        color: AppTheme.surfaceWhite,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: AppTheme.cardBorder),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Container(padding: const EdgeInsets.all(10), decoration: BoxDecoration(color: iconBg, borderRadius: BorderRadius.circular(12)), child: Icon(icon, color: iconColor, size: 22)),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
                decoration: BoxDecoration(color: isBadgePositive ? AppTheme.lightGreenBg : const Color(0xFFFEF2F2), borderRadius: BorderRadius.circular(20)),
                child: Text(badgeText, style: TextStyle(color: isBadgePositive ? AppTheme.accentGreen : const Color(0xFFEF4444), fontSize: 12, fontWeight: FontWeight.w600)),
              ),
            ],
          ),
          const SizedBox(height: 16),
          Text(title, style: const TextStyle(fontSize: 13, color: AppTheme.textSecondary)),
          const SizedBox(height: 6),
          Text(value, style: const TextStyle(fontSize: 20, fontWeight: FontWeight.bold, color: AppTheme.textPrimary)),
        ],
      ),
    );
  }

  // Business Units List
  Widget _buildBusinessUnitsSection(BuildContext context) {
    final auth = context.watch<AuthProvider>();
    final usahaProv = context.watch<UsahaProvider>();
    final currency = NumberFormat.currency(locale: 'id_ID', symbol: 'Rp ', decimalDigits: 0);

    // Karyawan hanya melihat daftar unit usaha yang diizinkan untuknya
    final list = usahaProv.getDaftarUsahaForUser(auth.currentUser?.unitAksesIds ?? [], auth.isOwner);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            const Text('Unit Usaha Aktif & Klasifikasi BCG', style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: AppTheme.textPrimary)),
            TextButton(
              onPressed: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const UsahaScreen())),
              child: const Text('Kelola Unit', style: TextStyle(color: AppTheme.primaryBlue)),
            ),
          ],
        ),
        const SizedBox(height: 14),
        if (list.isEmpty)
          Container(
            padding: const EdgeInsets.symmetric(vertical: 36, horizontal: 20),
            decoration: BoxDecoration(
              color: AppTheme.surfaceWhite,
              borderRadius: BorderRadius.circular(16),
              border: Border.all(color: AppTheme.cardBorder),
            ),
            child: Center(
              child: Column(
                children: [
                  const Icon(Icons.storefront_outlined, size: 48, color: AppTheme.textMuted),
                  const SizedBox(height: 12),
                  const Text('Belum ada unit usaha yang didaftarkan.', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 15, color: AppTheme.textPrimary)),
                  const SizedBox(height: 4),
                  const Text('Daftarkan cabang atau entitas bisnis pertama Anda untuk mulai mengelola keuangan dan POS.', textAlign: TextAlign.center, style: TextStyle(fontSize: 13, color: AppTheme.textSecondary)),
                  const SizedBox(height: 16),
                  ElevatedButton.icon(
                    onPressed: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const UsahaScreen())),
                    icon: const Icon(Icons.add_rounded, size: 18),
                    label: const Text('Tambah Unit Usaha Pertama'),
                  ),
                ],
              ),
            ),
          )
        else
          ListView.separated(
            shrinkWrap: true,
            physics: const NeverScrollableScrollPhysics(),
            itemCount: list.length,
            separatorBuilder: (_, __) => const SizedBox(height: 12),
            itemBuilder: (context, index) {
              final usaha = list[index];
              return Container(
                padding: const EdgeInsets.all(18),
                decoration: BoxDecoration(color: AppTheme.surfaceWhite, borderRadius: BorderRadius.circular(16), border: Border.all(color: AppTheme.cardBorder)),
                child: Row(
                  children: [
                    CircleAvatar(radius: 22, backgroundColor: AppTheme.lightBlueBg, child: const Icon(Icons.storefront_rounded, color: AppTheme.primaryBlue, size: 24)),
                    const SizedBox(width: 16),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Row(
                            children: [
                              Text(usaha.nama, style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 16, color: AppTheme.textPrimary)),
                              const SizedBox(width: 8),
                              _buildTag(usaha.kategoriPortofolio),
                            ],
                          ),
                          const SizedBox(height: 4),
                          Text('${usaha.jenisUsaha} • ${usaha.lokasi}', style: const TextStyle(fontSize: 13, color: AppTheme.textSecondary)),
                        ],
                      ),
                    ),
                    Column(
                      crossAxisAlignment: CrossAxisAlignment.end,
                      children: [
                        Text(currency.format(usaha.pendapatanBulanIni), style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 15, color: AppTheme.primaryBlue)),
                        const SizedBox(height: 4),
                        Text(
                          'Laba: ${currency.format(usaha.labaBersih)}',
                          style: TextStyle(
                            fontSize: 12,
                            fontWeight: FontWeight.w600,
                            color: usaha.labaBersih >= 0 ? AppTheme.accentGreen : const Color(0xFFDC2626),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              );
            },
          ),
      ],
    );
  }

  Widget _buildTag(String kategori) {
    Color bg = AppTheme.lightBlueBg;
    Color text = AppTheme.primaryBlue;

    if (kategori == 'Star') {
      bg = const Color(0xFFFEF3C7);
      text = const Color(0xFFD97706);
    } else if (kategori == 'Cash Cow') {
      bg = AppTheme.lightGreenBg;
      text = AppTheme.accentGreen;
    }

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
      decoration: BoxDecoration(color: bg, borderRadius: BorderRadius.circular(6)),
      child: Text(kategori, style: TextStyle(color: text, fontSize: 11, fontWeight: FontWeight.w600)),
    );
  }

  // AI Alokasi Kas Card (Hanya ditampilkan untuk Owner)
  Widget _buildAllocationRecommendationCard(BuildContext context) {
    final isOwner = context.watch<AuthProvider>().isOwner;
    if (!isOwner) return const SizedBox.shrink();

    return Container(
      padding: const EdgeInsets.all(20),
      decoration: BoxDecoration(
        gradient: const LinearGradient(colors: [Color(0xFF1E40AF), Color(0xFF2563EB)], begin: Alignment.topLeft, end: Alignment.bottomRight),
        borderRadius: BorderRadius.circular(16),
      ),
      child: Row(
        children: [
          Container(padding: const EdgeInsets.all(12), decoration: BoxDecoration(color: Colors.white.withAlpha(38), borderRadius: BorderRadius.circular(12)), child: const Icon(Icons.auto_awesome_rounded, color: Colors.white, size: 28)),
          const SizedBox(width: 18),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: const [
                Text('Rekomendasi Realokasi Stok & Modal AI', style: TextStyle(color: Colors.white, fontSize: 16, fontWeight: FontWeight.bold)),
                SizedBox(height: 4),
                Text('AI menemukan surplus kas pada unit Cash Cow dan peluang realokasi stok fast-moving untuk mencegah stockout.', style: TextStyle(color: Color(0xFFDBEAFE), fontSize: 13, height: 1.4)),
              ],
            ),
          ),
          const SizedBox(width: 16),
          ElevatedButton(
            onPressed: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const AiHubScreen())),
            style: ElevatedButton.styleFrom(backgroundColor: AppTheme.accentGreen, foregroundColor: Colors.white),
            child: const Text('Buka AI Suite'),
          ),
        ],
      ),
    );
  }

  // Drawer Mobile
  Widget _buildNavigationDrawer(BuildContext context) {
    final auth = context.watch<AuthProvider>();

    return Drawer(
      child: ListView(
        padding: EdgeInsets.zero,
        children: [
          DrawerHeader(
            decoration: const BoxDecoration(color: AppTheme.primaryBlue),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                const Text('MultiUsaha', style: TextStyle(color: Colors.white, fontSize: 20, fontWeight: FontWeight.bold)),
                const SizedBox(height: 4),
                Text('User: ${auth.currentUser?.nama} (${auth.currentUser?.role.label})', style: const TextStyle(color: Colors.white70, fontSize: 12)),
              ],
            ),
          ),
          ListTile(leading: const Icon(Icons.dashboard_rounded, color: AppTheme.primaryBlue), title: const Text('Dashboard'), onTap: () => Navigator.pop(context)),
          ListTile(leading: const Icon(Icons.point_of_sale_rounded), title: const Text('Kasir POS'), onTap: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const PosScreen()))),
          ListTile(leading: const Icon(Icons.warehouse_rounded), title: const Text('Gudang & Transfer'), onTap: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const GudangScreen()))),
          ListTile(leading: const Icon(Icons.add_shopping_cart_rounded), title: const Text('Permintaan Stok'), onTap: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const PermintaanStokScreen()))),
          ListTile(leading: const Icon(Icons.auto_awesome_rounded), title: const Text('AI Suite (Owner)'), onTap: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const AiHubScreen()))),
          ListTile(leading: const Icon(Icons.smart_toy_rounded), title: const Text('Chatbot BI AI'), onTap: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const ChatAiScreen()))),
          ListTile(leading: const Icon(Icons.people_outline_rounded), title: const Text('Pengguna & Audit'), onTap: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const UserManagementScreen()))),
        ],
      ),
    );
  }

  // Mobile Bottom Bar
  Widget _buildMobileBottomBar(BuildContext context) {
    return BottomNavigationBar(
      currentIndex: 0,
      onTap: (index) {
        if (index == 1) Navigator.push(context, MaterialPageRoute(builder: (_) => const PosScreen()));
        if (index == 2) Navigator.push(context, MaterialPageRoute(builder: (_) => const GudangScreen()));
        if (index == 3) Navigator.push(context, MaterialPageRoute(builder: (_) => const AiHubScreen()));
      },
      selectedItemColor: AppTheme.primaryBlue,
      unselectedItemColor: AppTheme.textSecondary,
      type: BottomNavigationBarType.fixed,
      backgroundColor: AppTheme.surfaceWhite,
      items: const [
        BottomNavigationBarItem(icon: Icon(Icons.dashboard_rounded), label: 'Beranda'),
        BottomNavigationBarItem(icon: Icon(Icons.point_of_sale_rounded), label: 'Kasir'),
        BottomNavigationBarItem(icon: Icon(Icons.warehouse_rounded), label: 'Gudang'),
        BottomNavigationBarItem(icon: Icon(Icons.auto_awesome_rounded), label: 'AI Suite'),
      ],
    );
  }
}
