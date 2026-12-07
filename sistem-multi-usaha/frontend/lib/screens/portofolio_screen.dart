import 'package:flutter/material.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/portofolio.dart';
import '../providers/portofolio_provider.dart';
import '../theme/app_theme.dart';
import '../widgets/responsive_layout.dart';
import '../widgets/app_sidebar.dart';
import '../widgets/app_drawer.dart';
import 'dashboard_screen.dart';
import 'usaha_screen.dart';
import 'transaksi_screen.dart';

class PortofolioScreen extends StatefulWidget {
  const PortofolioScreen({super.key});

  @override
  State<PortofolioScreen> createState() => _PortofolioScreenState();
}

class _PortofolioScreenState extends State<PortofolioScreen> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        context.read<PortofolioProvider>().fetchPortfolio();
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final isMobile = ResponsiveLayout.isMobile(context);
    final provider = context.watch<PortofolioProvider>();

    return Scaffold(
      appBar: isMobile
          ? AppBar(
              backgroundColor: AppTheme.surfaceWhite,
              elevation: 0,
              title: const Text(
                'Matriks Portofolio BCG',
                style: TextStyle(
                    color: AppTheme.primaryBlue, fontWeight: FontWeight.bold),
              ),
            )
          : null,
      drawer: isMobile ? const AppMobileDrawer(activeRoute: 'portofolio') : null,
      body: Row(
        children: [
          if (!isMobile) const AppSidebar(activeRoute: 'portofolio'),
          Expanded(
            child: SafeArea(
              child: SingleChildScrollView(
                padding: EdgeInsets.symmetric(
                  horizontal: isMobile ? 16 : 32,
                  vertical: 24,
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (!isMobile) _buildDesktopHeader(),
                    if (!isMobile) const SizedBox(height: 24),
                    if (provider.isLoading)
                      const LinearProgressIndicator(minHeight: 2),
                    if (provider.lastError != null)
                      Padding(
                        padding: const EdgeInsets.only(bottom: 12),
                        child: Text(
                          provider.lastError!,
                          style: const TextStyle(
                            fontSize: 12,
                            color: Color(0xFFDC2626),
                          ),
                        ),
                      ),
                    _buildMatrixGrid(context, isMobile),
                    const SizedBox(height: 32),
                    _buildAdviceSummaryCard(context),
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

  Widget _buildDesktopHeader() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: const [
        Text(
          'Analisis Portofolio & Alokasi Modal (BCG Matrix)',
          style: TextStyle(
              fontSize: 24,
              fontWeight: FontWeight.w800,
              color: AppTheme.textPrimary),
        ),
        SizedBox(height: 4),
        Text(
          'Evaluasi posisi pertumbuhan pasar vs pangsa pasar relatif untuk strategi alokasi kas optimal.',
          style: TextStyle(fontSize: 14, color: AppTheme.textSecondary),
        ),
      ],
    );
  }

  Widget _buildMatrixGrid(BuildContext context, bool isMobile) {
    final provider = context.watch<PortofolioProvider>();

    final quadrants = [
      {
        'title': '⭐ STARS (Bintang)',
        'subtitle': 'Pertumbuhan Tinggi, Pangsa Pasar Tinggi',
        'color': const Color(0xFFD97706),
        'bg': const Color(0xFFFEF3C7),
        'borderColor': const Color(0xFFFDE68A),
        'items': provider.getByKategori('Star'),
      },
      {
        'title': '❓ QUESTION MARKS (Tanda Tanya)',
        'subtitle': 'Pertumbuhan Tinggi, Pangsa Pasar Rendah',
        'color': const Color(0xFF7E22CE),
        'bg': const Color(0xFFF3E8FF),
        'borderColor': const Color(0xFFE9D5FF),
        'items': provider.getByKategori('Question Mark'),
      },
      {
        'title': '🐄 CASH COWS (Sapi Perah)',
        'subtitle': 'Pertumbuhan Rendah, Pangsa Pasar Tinggi',
        'color': AppTheme.accentGreen,
        'bg': AppTheme.lightGreenBg,
        'borderColor': const Color(0xFFA7F3D0),
        'items': provider.getByKategori('Cash Cow'),
      },
      {
        'title': '🐕 DOGS (Anjing)',
        'subtitle': 'Pertumbuhan Rendah, Pangsa Pasar Rendah',
        'color': const Color(0xFFDC2626),
        'bg': const Color(0xFFFEF2F2),
        'borderColor': const Color(0xFFFECACA),
        'items': provider.getByKategori('Dog'),
      },
    ];

    return LayoutBuilder(
      builder: (context, constraints) {
        if (isMobile || constraints.maxWidth < 720) {
          return Column(
            children: quadrants
                .map((q) => Padding(
                      padding: const EdgeInsets.only(bottom: 16),
                      child: _buildQuadrantCard(q),
                    ))
                .toList(),
          );
        }
        final cardWidth = (constraints.maxWidth - 20) / 2;
        return Wrap(
          spacing: 20,
          runSpacing: 20,
          children: quadrants
              .map((q) => SizedBox(
                    width: cardWidth,
                    child: _buildQuadrantCard(q),
                  ))
              .toList(),
        );
      },
    );
  }

  Widget _buildQuadrantCard(Map<String, dynamic> q) {
    final List<BCGItem> items = q['items'];
    final currency =
        NumberFormat.currency(locale: 'id_ID', symbol: 'Rp ', decimalDigits: 0);

    return Container(
      padding: const EdgeInsets.all(20),
      decoration: BoxDecoration(
        color: AppTheme.surfaceWhite,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: q['borderColor'] as Color, width: 1.5),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Expanded(
                child: Text(
                  q['title'] as String,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 15,
                    fontWeight: FontWeight.bold,
                    color: q['color'] as Color,
                  ),
                ),
              ),
              const SizedBox(width: 8),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                decoration: BoxDecoration(
                  color: q['bg'] as Color,
                  borderRadius: BorderRadius.circular(8),
                ),
                child: Text(
                  '${items.length} Unit',
                  style: TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.bold,
                      color: q['color'] as Color),
                ),
              ),
            ],
          ),
          const SizedBox(height: 4),
          Text(
            q['subtitle'] as String,
            style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
          ),
          const SizedBox(height: 16),
          if (items.isEmpty)
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 24),
              child: Center(
                child: Text('Tidak ada unit usaha di kuadran ini',
                    style: TextStyle(color: AppTheme.textMuted, fontSize: 13)),
              ),
            )
          else
            ...items.map((item) => Container(
                  margin: const EdgeInsets.only(bottom: 12),
                  padding: const EdgeInsets.all(12),
                  decoration: BoxDecoration(
                    color: const Color(0xFFF8FAFC),
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: AppTheme.cardBorder),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          Expanded(
                            child: Text(
                              item.namaUsaha,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(
                                  fontWeight: FontWeight.bold, fontSize: 14),
                            ),
                          ),
                          const SizedBox(width: 8),
                          Text(
                            currency.format(item.arusKas),
                            style: const TextStyle(
                                fontSize: 13,
                                fontWeight: FontWeight.bold,
                                color: AppTheme.primaryBlue),
                          ),
                        ],
                      ),
                      const SizedBox(height: 6),
                      Wrap(
                        spacing: 6,
                        runSpacing: 6,
                        children: [
                          _buildPill('Growth: +${item.growthRate}%'),
                          _buildPill('Market Share: ${item.marketShare}x'),
                        ],
                      ),
                      const SizedBox(height: 8),
                      Text(
                        '💡 ${item.rekomendasi}',
                        style: const TextStyle(
                            fontSize: 12,
                            color: AppTheme.textSecondary,
                            height: 1.3),
                      ),
                    ],
                  ),
                )),
        ],
      ),
    );
  }

  Widget _buildPill(String text) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
      decoration: BoxDecoration(
        color: AppTheme.surfaceWhite,
        borderRadius: BorderRadius.circular(6),
        border: Border.all(color: AppTheme.cardBorder),
      ),
      child: Text(text,
          style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary)),
    );
  }

  Widget _buildAdviceSummaryCard(BuildContext context) {
    final provider = context.watch<PortofolioProvider>();
    final policies = provider.kebijakanAlokasi.isNotEmpty
        ? provider.kebijakanAlokasi
        : const [
            'Alihkan 20% kas dari Cash Cow ke Question Mark untuk meningkatkan pangsa pasar sebelum pasar jenuh.',
            'Dukung penuh kebutuhan ekspansi Star dari kas internal Star dan surplus Cash Cow.',
            'Tinjau unit di kuadran Dog: jika pertumbuhan tidak membaik dalam 2 kuartal, lakukan divestasi aset.',
          ];
    final policyText = policies
        .asMap()
        .entries
        .map((entry) => '${entry.key + 1}. ${entry.value}')
        .join('\n');

    return Container(
      padding: EdgeInsets.all(ResponsiveLayout.isCompactPhone(context) ? 16 : 24),
      decoration: BoxDecoration(
        color: AppTheme.lightBlueBg,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: AppTheme.secondaryBlue.withAlpha(50)),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Container(
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: AppTheme.primaryBlue,
              borderRadius: BorderRadius.circular(12),
            ),
            child: const Icon(Icons.account_tree_rounded,
                color: Colors.white, size: 28),
          ),
          const SizedBox(width: 18),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text(
                  'Kebijakan Alokasi Modal Strategis',
                  style: TextStyle(
                      fontSize: 16,
                      fontWeight: FontWeight.bold,
                      color: AppTheme.primaryBlue),
                ),
                const SizedBox(height: 6),
                Text(
                  policyText,
                  style: const TextStyle(
                      fontSize: 13, color: AppTheme.textPrimary, height: 1.5),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildMobileBottomBar(BuildContext context) {
    return BottomNavigationBar(
      currentIndex: 3,
      onTap: (index) {
        if (index == 0) {
          Navigator.pushReplacement(context,
              MaterialPageRoute(builder: (_) => const DashboardScreen()));
        } else if (index == 1) {
          Navigator.pushReplacement(
              context, MaterialPageRoute(builder: (_) => const UsahaScreen()));
        } else if (index == 2) {
          Navigator.pushReplacement(context,
              MaterialPageRoute(builder: (_) => const TransaksiScreen()));
        }
      },
      selectedItemColor: AppTheme.primaryBlue,
      unselectedItemColor: AppTheme.textSecondary,
      type: BottomNavigationBarType.fixed,
      backgroundColor: AppTheme.surfaceWhite,
      items: const [
        BottomNavigationBarItem(
            icon: Icon(Icons.dashboard_rounded), label: 'Dashboard'),
        BottomNavigationBarItem(
            icon: Icon(Icons.storefront_rounded), label: 'Usaha'),
        BottomNavigationBarItem(
            icon: Icon(Icons.receipt_long_rounded), label: 'Transaksi'),
        BottomNavigationBarItem(
            icon: Icon(Icons.pie_chart_rounded), label: 'Portofolio'),
      ],
    );
  }
}
