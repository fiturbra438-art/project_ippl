import 'package:flutter/material.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/notifikasi_model.dart';
import '../providers/notifikasi_provider.dart';
import '../theme/app_theme.dart';
import '../widgets/responsive_layout.dart';
import '../widgets/app_navigator.dart';
import 'dashboard_screen.dart';
import 'permintaan_stok_screen.dart';
import 'produk_screen.dart';

class NotifikasiScreen extends StatefulWidget {
  const NotifikasiScreen({super.key});

  @override
  State<NotifikasiScreen> createState() => _NotifikasiScreenState();
}

class _NotifikasiScreenState extends State<NotifikasiScreen> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        context.read<NotifikasiProvider>().fetchNotifikasiFromApi();
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final isMobile = ResponsiveLayout.isMobile(context);
    final provider = context.watch<NotifikasiProvider>();
    final dateFormat = DateFormat('dd MMM yyyy, HH:mm');

    return Scaffold(
      appBar: AppBar(
        backgroundColor: AppTheme.surfaceWhite,
        elevation: 0,
        leading: IconButton(
          icon: const Icon(Icons.arrow_back, color: AppTheme.textPrimary),
          onPressed: () => AppNavigator.backToDashboard(context, const DashboardScreen()),
        ),
        title: Row(
          children: [
            const Flexible(
              child: Text(
                'Pusat Notifikasi & Peringatan',
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: AppTheme.textPrimary, fontWeight: FontWeight.bold, fontSize: 18),
              ),
            ),
            if (provider.unreadCount > 0) ...[
              const SizedBox(width: 8),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                decoration: BoxDecoration(color: const Color(0xFFDC2626), borderRadius: BorderRadius.circular(10)),
                child: Text('${provider.unreadCount} baru', style: const TextStyle(color: Colors.white, fontSize: 11, fontWeight: FontWeight.bold)),
              ),
            ],
          ],
        ),
        actions: [
          IconButton(
            tooltip: 'Muat Ulang',
            icon: const Icon(Icons.refresh_rounded, color: AppTheme.primaryBlue),
            onPressed: () => provider.fetchNotifikasiFromApi(),
          ),
          if (provider.unreadCount > 0)
            isMobile
                ? IconButton(
                    tooltip: 'Tandai semua dibaca',
                    icon: const Icon(Icons.done_all_rounded, color: AppTheme.primaryBlue),
                    onPressed: () => provider.tandaiSemuaDibaca(),
                  )
                : TextButton(
                    onPressed: () => provider.tandaiSemuaDibaca(),
                    child: const Text('Tandai semua dibaca'),
                  ),
          SizedBox(width: isMobile ? 4 : 12),
        ],
      ),
      body: SafeArea(
        top: false,
        child: provider.isLoading && provider.daftarNotifikasi.isEmpty
            ? const Center(child: CircularProgressIndicator())
            : provider.daftarNotifikasi.isEmpty
                ? const Center(
                    child: Padding(
                      padding: EdgeInsets.all(24),
                      child: Text(
                        'Belum ada notifikasi baru (permintaan stok & stok kritis akan muncul di sini).',
                        textAlign: TextAlign.center,
                        style: TextStyle(color: AppTheme.textSecondary),
                      ),
                    ),
                  )
                : ListView.separated(
                    padding: EdgeInsets.symmetric(horizontal: isMobile ? 16 : 32, vertical: 20),
                    itemCount: provider.daftarNotifikasi.length,
                    separatorBuilder: (_, __) => const SizedBox(height: 12),
                    itemBuilder: (context, index) {
                      final n = provider.daftarNotifikasi[index];

                      return Material(
                        color: n.isDibaca ? AppTheme.surfaceWhite : const Color(0xFFF0F5FF),
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(16),
                          side: BorderSide(color: n.isDibaca ? AppTheme.cardBorder : AppTheme.secondaryBlue.withAlpha(50)),
                        ),
                        clipBehavior: Clip.antiAlias,
                        child: InkWell(
                          onTap: () {
                            provider.tandaiDibaca(n.id);
                            if (n.jenis == JenisNotifikasi.permintaanStok) {
                              AppNavigator.pushFullscreen(context, const PermintaanStokScreen());
                            } else if (n.jenis == JenisNotifikasi.stokMenipis) {
                              AppNavigator.pushFullscreen(context, const ProdukScreen());
                            }
                          },
                          child: Padding(
                            padding: const EdgeInsets.all(18),
                            child: Row(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                CircleAvatar(
                                  radius: 20,
                                  backgroundColor: _getBgColor(n.jenis),
                                  child: Icon(_getIcon(n.jenis), color: _getIconColor(n.jenis), size: 20),
                                ),
                                const SizedBox(width: 14),
                                Expanded(
                                  child: Column(
                                    crossAxisAlignment: CrossAxisAlignment.start,
                                    children: [
                                      Row(
                                        crossAxisAlignment: CrossAxisAlignment.start,
                                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                                        children: [
                                          Expanded(
                                            child: Text(
                                              n.judul,
                                              style: TextStyle(
                                                fontWeight: n.isDibaca ? FontWeight.w600 : FontWeight.bold,
                                                fontSize: 14,
                                              ),
                                            ),
                                          ),
                                          const SizedBox(width: 8),
                                          Text(dateFormat.format(n.waktu), style: const TextStyle(fontSize: 11, color: AppTheme.textMuted)),
                                        ],
                                      ),
                                      const SizedBox(height: 4),
                                      Text(n.pesan, style: const TextStyle(fontSize: 13, height: 1.4, color: AppTheme.textPrimary)),
                                    ],
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                      );
                    },
                  ),
      ),
    );
  }

  IconData _getIcon(JenisNotifikasi jenis) {
    switch (jenis) {
      case JenisNotifikasi.stokMenipis:
        return Icons.inventory_2_outlined;
      case JenisNotifikasi.anomali:
        return Icons.warning_amber_rounded;
      case JenisNotifikasi.rekomendasiAi:
        return Icons.auto_awesome_rounded;
      case JenisNotifikasi.transferStok:
        return Icons.local_shipping_outlined;
      case JenisNotifikasi.permintaanStok:
        return Icons.add_shopping_cart_rounded;
    }
  }

  Color _getIconColor(JenisNotifikasi jenis) {
    switch (jenis) {
      case JenisNotifikasi.stokMenipis:
        return const Color(0xFFD97706);
      case JenisNotifikasi.anomali:
        return const Color(0xFFDC2626);
      case JenisNotifikasi.rekomendasiAi:
        return AppTheme.primaryBlue;
      case JenisNotifikasi.transferStok:
        return AppTheme.accentGreen;
      case JenisNotifikasi.permintaanStok:
        return const Color(0xFF4338CA);
    }
  }

  Color _getBgColor(JenisNotifikasi jenis) {
    switch (jenis) {
      case JenisNotifikasi.stokMenipis:
        return const Color(0xFFFEF3C7);
      case JenisNotifikasi.anomali:
        return const Color(0xFFFEF2F2);
      case JenisNotifikasi.rekomendasiAi:
        return AppTheme.lightBlueBg;
      case JenisNotifikasi.transferStok:
        return AppTheme.lightGreenBg;
      case JenisNotifikasi.permintaanStok:
        return const Color(0xFFE0E7FF);
    }
  }
}
