import 'package:flutter/material.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/ai_models.dart';
import '../providers/ai_suite_provider.dart';
import '../theme/app_theme.dart';
import '../widgets/app_navigator.dart';
import '../widgets/responsive_layout.dart';
import 'dashboard_screen.dart';

class AiHubScreen extends StatefulWidget {
  const AiHubScreen({super.key});

  @override
  State<AiHubScreen> createState() => _AiHubScreenState();
}

class _AiHubScreenState extends State<AiHubScreen>
    with SingleTickerProviderStateMixin {
  late TabController _tabController;
  final currency =
      NumberFormat.currency(locale: 'id_ID', symbol: 'Rp ', decimalDigits: 0);

  @override
  void initState() {
    super.initState();
    _tabController = TabController(length: 4, vsync: this);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        context.read<AiSuiteProvider>().fetchAll();
      }
    });
  }

  @override
  void dispose() {
    _tabController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final isMobile = ResponsiveLayout.isMobile(context);
    final ai = context.watch<AiSuiteProvider>();

    return Scaffold(
      appBar: AppBar(
        backgroundColor: AppTheme.surfaceWhite,
        elevation: 0,
        leading: IconButton(
          icon: const Icon(Icons.arrow_back, color: AppTheme.textPrimary),
          onPressed: () => AppNavigator.backToDashboard(context, const DashboardScreen()),
        ),
        title: const Row(
          children: [
            Icon(Icons.auto_awesome_rounded,
                color: AppTheme.primaryBlue, size: 22),
            SizedBox(width: 8),
            Expanded(
              child: Text(
                'Owner AI Intelligence Suite',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                    color: AppTheme.textPrimary,
                    fontWeight: FontWeight.bold,
                    fontSize: 18),
              ),
            ),
          ],
        ),
        bottom: TabBar(
          controller: _tabController,
          isScrollable: !ResponsiveLayout.isDesktop(context),
          tabAlignment: !ResponsiveLayout.isDesktop(context) ? TabAlignment.start : TabAlignment.fill,
          labelColor: AppTheme.primaryBlue,
          unselectedLabelColor: AppTheme.textSecondary,
          indicatorColor: AppTheme.primaryBlue,
          tabs: const [
            Tab(
                icon: Icon(Icons.show_chart_rounded, size: 18),
                text: 'Prediksi Permintaan'),
            Tab(
                icon: Icon(Icons.move_up_rounded, size: 18),
                text: 'Realokasi Stok AI'),
            Tab(
                icon: Icon(Icons.security_update_warning_rounded, size: 18),
                text: 'Deteksi Anomali'),
            Tab(
                icon: Icon(Icons.calculate_outlined, size: 18),
                text: 'Simulasi What-If Modal'),
          ],
        ),
      ),
      body: SafeArea(
        top: false,
        child: Column(
          children: [
            if (ai.isLoading) const LinearProgressIndicator(minHeight: 2),
            if (ai.lastError != null)
              Container(
                width: double.infinity,
                color: const Color(0xFFFEF2F2),
                padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                child: Text(
                  ai.lastError!,
                  style: const TextStyle(
                    fontSize: 12,
                    color: Color(0xFFDC2626),
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            Expanded(
              child: TabBarView(
                controller: _tabController,
                children: [
                  _buildPrediksiPermintaanTab(context, isMobile),
                  _buildRealokasiStokTab(context, isMobile),
                  _buildDeteksiAnomaliTab(context, isMobile),
                  _buildWhatIfSimulasiTab(context, isMobile),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  // TAB 1: Prediksi Permintaan 7 & 30 Hari
  Widget _buildPrediksiPermintaanTab(BuildContext context, bool isMobile) {
    final ai = context.watch<AiSuiteProvider>();
    final maxPrediksi = ai.listPrediksi.fold<double>(
      0,
      (max, item) => item.prediksi > max ? item.prediksi : max,
    );

    return SingleChildScrollView(
      padding:
          EdgeInsets.symmetric(horizontal: isMobile ? 16 : 32, vertical: 20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 12,
            runSpacing: 10,
            children: [
              const Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Ramalan Penjualan & Permintaan Stok',
                      style:
                          TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
                  SizedBox(height: 2),
                  Text(
                      'Estimasi machine learning untuk mencegah stockout & overstock',
                      style: TextStyle(
                          fontSize: 12, color: AppTheme.textSecondary)),
                ],
              ),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                children: [
                  ChoiceChip(
                    label: const Text('7 Hari'),
                    selected: ai.horizonHari == 7,
                    selectedColor: AppTheme.lightBlueBg,
                    labelStyle: TextStyle(
                        fontWeight: FontWeight.bold,
                        color: ai.horizonHari == 7
                            ? AppTheme.primaryBlue
                            : AppTheme.textSecondary),
                    onSelected: (_) => ai.setHorizonHari(7),
                  ),
                  ChoiceChip(
                    label: const Text('30 Hari'),
                    selected: ai.horizonHari == 30,
                    selectedColor: AppTheme.lightBlueBg,
                    labelStyle: TextStyle(
                        fontWeight: FontWeight.bold,
                        color: ai.horizonHari == 30
                            ? AppTheme.primaryBlue
                            : AppTheme.textSecondary),
                    onSelected: (_) => ai.setHorizonHari(30),
                  ),
                ],
              ),
            ],
          ),
          const SizedBox(height: 16),
          // Legend status
          Wrap(
            spacing: 14,
            runSpacing: 8,
            children: [
              _buildLegend(
                  const Color(0xFFDC2626), 'Risiko Kehabisan (Stockout)'),
              _buildLegend(
                  const Color(0xFFD97706), 'Risiko Kelebihan (Overstock)'),
              _buildLegend(AppTheme.primaryBlue, 'Aman / Optimal'),
            ],
          ),
          const SizedBox(height: 18),
          // Visualisasi Bar Prediksi vs Aktual
          Container(
            padding: const EdgeInsets.all(20),
            decoration: BoxDecoration(
              color: AppTheme.surfaceWhite,
              borderRadius: BorderRadius.circular(16),
              border: Border.all(color: AppTheme.cardBorder),
            ),
            child: ai.listPrediksi.isEmpty
                ? const Padding(
                    padding: EdgeInsets.symmetric(vertical: 24),
                    child: Center(
                      child: Text(
                        'Belum ada data prediksi untuk unit ini.',
                        style:
                            TextStyle(color: AppTheme.textMuted, fontSize: 13),
                      ),
                    ),
                  )
                : Column(
                    children: ai.listPrediksi.map((p) {
                      final isRiskOut = p.statusRisiko == 'RISIKO_KEHABISAN';
                      final isRiskOver = p.statusRisiko == 'RISIKO_KELEBIHAN';
                      Color barColor = isRiskOut
                          ? const Color(0xFFDC2626)
                          : (isRiskOver
                              ? const Color(0xFFD97706)
                              : AppTheme.primaryBlue);

                      final progressBar = ClipRRect(
                        borderRadius: BorderRadius.circular(6),
                        child: LinearProgressIndicator(
                          value: maxPrediksi > 0
                              ? (p.prediksi / maxPrediksi).clamp(0.05, 1.0)
                              : 0.05,
                          minHeight: 14,
                          backgroundColor: const Color(0xFFF1F5F9),
                          valueColor: AlwaysStoppedAnimation<Color>(barColor),
                        ),
                      );
                      final riskBadge = isRiskOut
                          ? Container(
                              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                              decoration: BoxDecoration(
                                  color: const Color(0xFFFEF2F2),
                                  borderRadius: BorderRadius.circular(4)),
                              child: const Text('Stockout',
                                  style: TextStyle(
                                      fontSize: 10,
                                      fontWeight: FontWeight.bold,
                                      color: Color(0xFFDC2626))),
                            )
                          : (isRiskOver
                              ? Container(
                                  padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                                  decoration: BoxDecoration(
                                      color: const Color(0xFFFEF3C7),
                                      borderRadius: BorderRadius.circular(4)),
                                  child: const Text('Overstock',
                                      style: TextStyle(
                                          fontSize: 10,
                                          fontWeight: FontWeight.bold,
                                          color: Color(0xFFD97706))),
                                )
                              : null);

                      if (isMobile) {
                        return Padding(
                          padding: const EdgeInsets.only(bottom: 14),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Row(
                                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                                children: [
                                  Expanded(
                                    child: Text(
                                      p.periode,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 12),
                                    ),
                                  ),
                                  const SizedBox(width: 8),
                                  Text(
                                    '${p.prediksi.toInt()} unit',
                                    style: TextStyle(fontWeight: FontWeight.bold, fontSize: 12, color: barColor),
                                  ),
                                  if (riskBadge != null) ...[
                                    const SizedBox(width: 6),
                                    riskBadge,
                                  ],
                                ],
                              ),
                              const SizedBox(height: 6),
                              progressBar,
                            ],
                          ),
                        );
                      }

                      return Padding(
                        padding: const EdgeInsets.only(bottom: 12),
                        child: Row(
                          children: [
                            SizedBox(
                                width: 68,
                                child: Text(p.periode,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: const TextStyle(
                                        fontWeight: FontWeight.w600,
                                        fontSize: 12))),
                            Expanded(child: progressBar),
                            const SizedBox(width: 14),
                            SizedBox(
                              width: 84,
                              child: Text(
                                '${p.prediksi.toInt()} unit',
                                style: TextStyle(
                                    fontWeight: FontWeight.bold,
                                    fontSize: 12,
                                    color: barColor),
                              ),
                            ),
                            if (riskBadge != null) riskBadge,
                          ],
                        ),
                      );
                    }).toList(),
                  ),
          ),
        ],
      ),
    );
  }

  Widget _buildLegend(Color color, String label) {
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Container(
            width: 10,
            height: 10,
            decoration: BoxDecoration(color: color, shape: BoxShape.circle)),
        const SizedBox(width: 6),
        Flexible(
          child: Text(label,
              style:
                  const TextStyle(fontSize: 11, color: AppTheme.textSecondary)),
        ),
      ],
    );
  }

  // TAB 2: Realokasi Stok AI
  Widget _buildRealokasiStokTab(BuildContext context, bool isMobile) {
    final ai = context.watch<AiSuiteProvider>();

    if (ai.daftarRealokasi.isEmpty) {
      return const Center(
        child: Padding(
          padding: EdgeInsets.all(24),
          child: Text(
            'Belum ada rekomendasi realokasi stok. Stok antar cabang masih seimbang.',
            textAlign: TextAlign.center,
            style: TextStyle(color: AppTheme.textMuted, fontSize: 13),
          ),
        ),
      );
    }

    return ListView.separated(
      padding:
          EdgeInsets.symmetric(horizontal: isMobile ? 16 : 32, vertical: 20),
      itemCount: ai.daftarRealokasi.length,
      separatorBuilder: (_, __) => const SizedBox(height: 14),
      itemBuilder: (context, index) {
        final r = ai.daftarRealokasi[index];

        return Container(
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
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        const Icon(Icons.auto_awesome_rounded,
                            color: AppTheme.secondaryBlue, size: 20),
                        const SizedBox(width: 8),
                        Expanded(
                          child: Text(
                              'Rekomendasi Pindahkan ${r.jumlahPindah} Unit: ${r.namaProduk}',
                              style: const TextStyle(
                                  fontWeight: FontWeight.bold, fontSize: 15)),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: 8),
                  _buildStatusChip(r.status),
                ],
              ),
              const SizedBox(height: 12),
              Container(
                padding: const EdgeInsets.all(12),
                decoration: BoxDecoration(
                    color: AppTheme.lightBlueBg,
                    borderRadius: BorderRadius.circular(10)),
                child: Row(
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          const Text('Unit Sumber (Kelebihan):',
                              style: TextStyle(
                                  fontSize: 11, color: AppTheme.textMuted)),
                          Text(r.unitSumber,
                              style: const TextStyle(
                                  fontWeight: FontWeight.w600, fontSize: 12)),
                        ],
                      ),
                    ),
                    const Icon(Icons.arrow_forward_rounded,
                        color: AppTheme.primaryBlue, size: 18),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.end,
                        children: [
                          const Text('Unit Tujuan (Kekurangan):',
                              style: TextStyle(
                                  fontSize: 11, color: AppTheme.textMuted)),
                          Text(r.unitTujuan,
                              style: const TextStyle(
                                  fontWeight: FontWeight.w600, fontSize: 12)),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 12),
              Text('Alasan AI: "${r.alasanAi}"',
                  style: const TextStyle(
                      fontSize: 13, height: 1.4, color: AppTheme.textPrimary)),
              const SizedBox(height: 4),
              Text(
                  'Estimasi Efisiensi Biaya Pembelian Baru: ${currency.format(r.estimasiHematBiaya)}',
                  style: const TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.bold,
                      color: AppTheme.accentGreen)),
              const Divider(height: 22),
              Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 12,
                runSpacing: 10,
                children: [
                  const Text(
                      'Membuat pengajuan transfer (status pending); stok berubah setelah disetujui & dikirim di menu Gudang.',
                      style: TextStyle(
                          fontSize: 11,
                          fontStyle: FontStyle.italic,
                          color: AppTheme.textMuted)),
                  if (r.status == StatusRekomendasi.pending)
                    ElevatedButton(
                      onPressed: () async {
                        final messenger = ScaffoldMessenger.of(context);
                        final err = await context
                            .read<AiSuiteProvider>()
                            .jalankanRealokasi(r);
                        messenger.showSnackBar(SnackBar(
                          content: Text(err ??
                              'Pengajuan transfer stok berhasil dibuat.'),
                        ));
                      },
                      child: const Text('Ajukan Transfer'),
                    ),
                ],
              ),
            ],
          ),
        );
      },
    );
  }

  Widget _buildStatusChip(StatusRekomendasi status) {
    Color bg = const Color(0xFFFEF3C7);
    Color text = const Color(0xFFD97706);

    if (status == StatusRekomendasi.disetujui) {
      bg = AppTheme.lightGreenBg;
      text = AppTheme.accentGreen;
    } else if (status == StatusRekomendasi.ditolak) {
      bg = const Color(0xFFFEF2F2);
      text = const Color(0xFFDC2626);
    }

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
      decoration:
          BoxDecoration(color: bg, borderRadius: BorderRadius.circular(8)),
      child: Text(status.name.toUpperCase(),
          style: TextStyle(
              fontWeight: FontWeight.bold, fontSize: 11, color: text)),
    );
  }

  // TAB 3: Deteksi Anomali
  Widget _buildDeteksiAnomaliTab(BuildContext context, bool isMobile) {
    final ai = context.watch<AiSuiteProvider>();
    final dateFormat = DateFormat('dd MMM yyyy, HH:mm');

    if (ai.daftarAnomali.isEmpty) {
      return const Center(
        child: Padding(
          padding: EdgeInsets.all(24),
          child: Text(
            'Tidak ada anomali terdeteksi. Operasional bisnis terpantau aman.',
            textAlign: TextAlign.center,
            style: TextStyle(color: AppTheme.textMuted, fontSize: 13),
          ),
        ),
      );
    }

    return ListView.separated(
      padding:
          EdgeInsets.symmetric(horizontal: isMobile ? 16 : 32, vertical: 20),
      itemCount: ai.daftarAnomali.length,
      separatorBuilder: (_, __) => const SizedBox(height: 14),
      itemBuilder: (context, index) {
        final a = ai.daftarAnomali[index];
        final isTinggi = a.tingkatKeparahan == 'TINGGI';

        return Container(
          padding: const EdgeInsets.all(20),
          decoration: BoxDecoration(
            color: AppTheme.surfaceWhite,
            borderRadius: BorderRadius.circular(16),
            border: Border.all(
                color: a.isDiselesaikan
                    ? AppTheme.cardBorder
                    : (isTinggi
                        ? const Color(0xFFFECACA)
                        : const Color(0xFFFDE68A))),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Icon(Icons.warning_amber_rounded,
                            color: isTinggi
                                ? const Color(0xFFDC2626)
                                : const Color(0xFFD97706),
                            size: 22),
                        const SizedBox(width: 8),
                        Expanded(
                          child: Text(a.judul,
                              style: const TextStyle(
                                  fontWeight: FontWeight.bold, fontSize: 15)),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: 8),
                  Container(
                    padding:
                        const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                    decoration: BoxDecoration(
                      color: a.isDiselesaikan
                          ? AppTheme.lightGreenBg
                          : (isTinggi
                              ? const Color(0xFFFEF2F2)
                              : const Color(0xFFFEF3C7)),
                      borderRadius: BorderRadius.circular(6),
                    ),
                    child: Text(
                      a.isDiselesaikan
                          ? 'SELESAI DITELUSURI'
                          : 'KEPARAHAN: ${a.tingkatKeparahan}',
                      style: TextStyle(
                        fontSize: 10,
                        fontWeight: FontWeight.bold,
                        color: a.isDiselesaikan
                            ? AppTheme.accentGreen
                            : (isTinggi
                                ? const Color(0xFFDC2626)
                                : const Color(0xFFD97706)),
                      ),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 10),
              Text('Kasus: ${a.unitKasus} vs Pembanding: ${a.unitPembanding}',
                  style: const TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w600,
                      color: AppTheme.textSecondary)),
              const SizedBox(height: 8),
              Text(a.deskripsi,
                  style: const TextStyle(
                      fontSize: 13, height: 1.45, color: AppTheme.textPrimary)),
              const SizedBox(height: 10),
              Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 8,
                runSpacing: 6,
                children: [
                  Text(
                      'Potensi Kebocoran: ${a.potensiKerugian} • Terdeteksi: ${dateFormat.format(a.waktuDeteksi)}',
                      style: const TextStyle(
                          fontSize: 12,
                          fontWeight: FontWeight.bold,
                          color: Color(0xFFDC2626))),
                  TextButton(
                    onPressed: () async {
                      final messenger = ScaffoldMessenger.of(context);
                      final ok = await context
                          .read<AiSuiteProvider>()
                          .setAnomaliDiselesaikan(a, !a.isDiselesaikan);
                      if (!ok) {
                        messenger.showSnackBar(const SnackBar(
                            content: Text('Gagal menyimpan tindak lanjut.')));
                      }
                    },
                    child: Text(a.isDiselesaikan
                        ? 'Buka kembali'
                        : 'Tandai selesai ditelusuri'),
                  ),
                ],
              ),
            ],
          ),
        );
      },
    );
  }

  // TAB 4: Simulasi What-If Alokasi Modal
  Widget _buildWhatIfSimulasiTab(BuildContext context, bool isMobile) {
    final ai = context.watch<AiSuiteProvider>();

    return SingleChildScrollView(
      padding:
          EdgeInsets.symmetric(horizontal: isMobile ? 16 : 32, vertical: 20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text('Simulasi What-If Alokasi Modal Lintas Cabang',
              style: TextStyle(fontWeight: FontWeight.bold, fontSize: 18)),
          const SizedBox(height: 4),
          const Text(
              'Uji skenario persentase surplus kas yang dialihkan ke unit berkembang dan lihat proyeksi kenaikan omzetnya.',
              style: TextStyle(fontSize: 13, color: AppTheme.textSecondary)),
          const SizedBox(height: 20),
          Container(
            padding: const EdgeInsets.all(22),
            decoration: BoxDecoration(
              color: AppTheme.surfaceWhite,
              borderRadius: BorderRadius.circular(16),
              border: Border.all(color: AppTheme.cardBorder),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Expanded(
                      child: Text('Unit Sumber Surplus (Cash Cow):',
                          style: TextStyle(
                              fontSize: 13, color: AppTheme.textSecondary)),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                          '${ai.unitSumberNama} (Surplus: ${currency.format(ai.nominalSurplusKasLaundry)})',
                          textAlign: TextAlign.right,
                          style: const TextStyle(
                              fontWeight: FontWeight.bold, fontSize: 13)),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Expanded(
                      child: Text('Unit Penerima Investasi:',
                          style: TextStyle(
                              fontSize: 13, color: AppTheme.textSecondary)),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text('${ai.unitTujuanNama} (${ai.unitTujuanKategori})',
                          textAlign: TextAlign.right,
                          style: const TextStyle(
                              fontWeight: FontWeight.bold,
                              fontSize: 13,
                              color: AppTheme.primaryBlue)),
                    ),
                  ],
                ),
                const Divider(height: 28),
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Expanded(
                      child: Text('Pilih Persentase Surplus Kas Dialihkan:',
                          style: TextStyle(
                              fontWeight: FontWeight.bold, fontSize: 14)),
                    ),
                    const SizedBox(width: 8),
                    Flexible(
                      child: Text(
                          '${ai.persenAlokasiSurplus.toInt()}% (${currency.format(ai.modalDialokasikan)})',
                          textAlign: TextAlign.right,
                          style: const TextStyle(
                              fontWeight: FontWeight.w900,
                              fontSize: 15,
                              color: AppTheme.primaryBlue)),
                    ),
                  ],
                ),
                Slider(
                  value: ai.persenAlokasiSurplus,
                  min: 5,
                  max: 50,
                  divisions: 9,
                  activeColor: AppTheme.primaryBlue,
                  onChanged: (val) => ai.setPersenAlokasi(val),
                ),
                const SizedBox(height: 16),
                // Hasil Simulasi What-If
                Container(
                  padding: const EdgeInsets.all(16),
                  decoration: BoxDecoration(
                    color: AppTheme.lightGreenBg,
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: const Color(0xFFA7F3D0)),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Row(
                        children: [
                          Icon(Icons.insights_rounded,
                              color: AppTheme.accentGreen, size: 20),
                          SizedBox(width: 8),
                          Expanded(
                            child: Text('Hasil Simulasi AI & Proyeksi Dampak Bisnis:',
                                style: TextStyle(
                                    fontWeight: FontWeight.bold,
                                    fontSize: 14,
                                    color: AppTheme.accentGreen)),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          const Expanded(child: Text('Modal Baru Disuntikkan:')),
                          const SizedBox(width: 8),
                          Text(currency.format(ai.modalDialokasikan),
                              style:
                                  const TextStyle(fontWeight: FontWeight.bold)),
                        ],
                      ),
                      const SizedBox(height: 6),
                      Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          const Expanded(child: Text('Proyeksi Kenaikan Omzet Unit Penerima:')),
                          const SizedBox(width: 8),
                          Text(
                              '+${currency.format(ai.proyeksiKenaikanOmzetPenerima)}',
                              style: const TextStyle(
                                  fontWeight: FontWeight.bold,
                                  color: AppTheme.accentGreen)),
                        ],
                      ),
                      const SizedBox(height: 6),
                      Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          const Expanded(child: Text('Estimasi Laju Pertumbuhan Baru:')),
                          const SizedBox(width: 8),
                          Text(
                              '+${ai.proyeksiPertumbuhanPersenPenerima.toStringAsFixed(1)}%',
                              style: const TextStyle(
                                  fontWeight: FontWeight.bold,
                                  color: AppTheme.primaryBlue)),
                        ],
                      ),
                    ],
                  ),
                ),
                const SizedBox(height: 20),
                Align(
                  alignment: Alignment.centerRight,
                  child: ElevatedButton.icon(
                    onPressed: null,
                    icon: const Icon(Icons.check_circle_outline_rounded),
                    label: const Text('Eksekusi dinonaktifkan — preview saja'),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
