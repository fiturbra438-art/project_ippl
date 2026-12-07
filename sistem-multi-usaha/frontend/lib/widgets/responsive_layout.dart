import 'package:flutter/material.dart';

class ResponsiveLayout extends StatelessWidget {
  final Widget mobile;
  final Widget? tablet;
  final Widget desktop;

  const ResponsiveLayout({
    super.key,
    required this.mobile,
    this.tablet,
    required this.desktop,
  });

  // Tablet potret (< 900px) menggunakan AppBar + Drawer agar area konten tidak terhimpit sidebar 250px.
  static bool isMobile(BuildContext context) =>
      MediaQuery.sizeOf(context).width < 900;

  static bool isCompactPhone(BuildContext context) =>
      MediaQuery.sizeOf(context).width < 600;

  static bool isTablet(BuildContext context) {
    final width = MediaQuery.sizeOf(context).width;
    return width >= 900 && width < 1180;
  }

  static bool isDesktop(BuildContext context) =>
      MediaQuery.sizeOf(context).width >= 1180;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        if (constraints.maxWidth >= 1180) {
          return desktop;
        } else if (constraints.maxWidth >= 900) {
          return tablet ?? desktop;
        } else {
          return mobile;
        }
      },
    );
  }
}
